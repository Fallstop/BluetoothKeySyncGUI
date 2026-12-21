//! Pairing key fields. A record keeps the groups it was paired with: an edit
//! changes a saved value, and only the optional keys can be added or removed.
use super::{Control, Setting, Setting::*, Values};
use anyhow::{Context, Result, ensure};

pub(super) struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub control: Control,
}

const SECURITY: Control = Control::Choice(&[
    ("0", "Legacy"),
    ("1", "Legacy · MITM"),
    ("2", "Secure"),
    ("3", "Secure · MITM"),
]);
const KEY_SIZE: Control = Control::Number(7, 16);
const EDIV: Control = Control::Number(0, 65535);
const COUNTER: Control = Control::Number(0, u32::MAX);
const SECURITY_HINT: &str = "How the key was generated and whether pairing was authenticated.";
const SIZE_HINT: &str = "Negotiated key length, 7–16 bytes.";
const EDIV_HINT: &str = "Encrypted diversifier. 0 for Secure Connections.";
const RAND_HINT: &str = "64-bit random number, decimal or 0x hex. 0 for Secure Connections.";
const COUNTER_HINT: &str = "Sign counter of the last signed packet.";
const SIGNED_HINT: &str = "Whether the signing key came from an authenticated pairing.";

impl Setting {
    pub const KEYS: [Self; 21] = [
        LinkKey,
        LinkKeyType,
        PinLength,
        LongTermKey,
        KeySize,
        Ediv,
        Rand,
        LeSecurity,
        AuthRequest,
        PeripheralKey,
        PeripheralKeySize,
        PeripheralEdiv,
        PeripheralRand,
        PeripheralSecurity,
        IdentityKey,
        LocalCsrk,
        LocalCounter,
        LocalAuthenticated,
        RemoteCsrk,
        RemoteCounter,
        RemoteAuthenticated,
    ];
    /// Each signing key owns the fields that describe it.
    pub(crate) const SIGNING: [(Self, [Self; 2]); 2] = [
        (LocalCsrk, [LocalCounter, LocalAuthenticated]),
        (RemoteCsrk, [RemoteCounter, RemoteAuthenticated]),
    ];

    /// Part of the pairing material, including the numbers that go with a key.
    pub fn is_key(self) -> bool {
        Self::KEYS.contains(&self)
    }

    /// The 128-bit values themselves. Never print one unless asked.
    pub fn is_secret(self) -> bool {
        self.control() == Control::Key
    }

    /// A pairing works without these, so a reset removes the saved value.
    pub fn optional_key(self) -> bool {
        matches!(self, IdentityKey | AuthRequest)
            || Self::SIGNING.iter().any(|(key, parts)| self == *key || parts.contains(&self))
    }

    /// The fields one system stores, whatever the device.
    pub(crate) fn stored_on(self, linux: bool) -> bool {
        match self {
            LinkKeyType | PinLength | LeSecurity | LocalAuthenticated | RemoteAuthenticated => linux,
            PeripheralKey | PeripheralKeySize | PeripheralEdiv | PeripheralRand
            | PeripheralSecurity => linux,
            AuthRequest => !linux,
            _ => true,
        }
    }
}

pub(super) fn describe(field: Setting) -> Field {
    let (key, label, hint, control) = match field {
        LinkKey => ("link-key", "Link key", "Classic pairing key, 32 hex digits.", Control::Key),
        LinkKeyType => (
            "link-key-type",
            "Link key type",
            "BlueZ key type 0–8. 4 is unauthenticated and 5 authenticated P-192.",
            Control::Number(0, 8),
        ),
        PinLength => {
            ("pin-length", "PIN length", "Digits in the legacy PIN, or 0.", Control::Number(0, 16))
        }
        LongTermKey => {
            ("ltk", "Long-term key", "Low Energy encryption key, 32 hex digits.", Control::Key)
        }
        KeySize => ("key-size", "Key size", SIZE_HINT, KEY_SIZE),
        Ediv => ("ediv", "EDIV", EDIV_HINT, EDIV),
        Rand => ("rand", "Rand", RAND_HINT, Control::Text),
        LeSecurity => ("le-security", "LE security", SECURITY_HINT, SECURITY),
        AuthRequest => (
            "auth-request",
            "Auth request",
            "Windows AuthReq bits requested during pairing, up to 0xFF.",
            Control::Number(0, 255),
        ),
        PeripheralKey => (
            "peripheral-ltk",
            "Peripheral key",
            "Long-term key used when the device connects to this computer.",
            Control::Key,
        ),
        PeripheralKeySize => ("peripheral-key-size", "Peripheral key size", SIZE_HINT, KEY_SIZE),
        PeripheralEdiv => ("peripheral-ediv", "Peripheral EDIV", EDIV_HINT, EDIV),
        PeripheralRand => ("peripheral-rand", "Peripheral Rand", RAND_HINT, Control::Text),
        PeripheralSecurity => ("peripheral-security", "Peripheral security", SECURITY_HINT, SECURITY),
        IdentityKey => {
            ("irk", "Identity key", "IRK that resolves the device’s private addresses.", Control::Key)
        }
        LocalCsrk => {
            ("local-csrk", "Local signing key", "CSRK this computer signs data with.", Control::Key)
        }
        LocalCounter => ("local-counter", "Local sign counter", COUNTER_HINT, COUNTER),
        LocalAuthenticated => {
            ("local-csrk-auth", "Local key authenticated", SIGNED_HINT, Control::Switch)
        }
        RemoteCsrk => {
            ("remote-csrk", "Remote signing key", "CSRK the device signs data with.", Control::Key)
        }
        RemoteCounter => ("remote-counter", "Remote sign counter", COUNTER_HINT, COUNTER),
        RemoteAuthenticated => {
            ("remote-csrk-auth", "Remote key authenticated", SIGNED_HINT, Control::Switch)
        }
        _ => unreachable!("not a pairing key field"),
    };
    Field { key, label, hint, control }
}

/// The key that makes each group exist on a record.
fn anchor(field: Setting) -> Option<Setting> {
    Some(match field {
        LinkKey | LinkKeyType | PinLength => LinkKey,
        LongTermKey | KeySize | Ediv | Rand | LeSecurity | AuthRequest => LongTermKey,
        PeripheralKey | PeripheralKeySize | PeripheralEdiv | PeripheralRand | PeripheralSecurity => {
            PeripheralKey
        }
        _ => return None,
    })
}

pub(super) fn supports(field: Setting, linux: bool, values: &Values) -> bool {
    if !field.stored_on(linux) {
        return false;
    }
    match anchor(field) {
        Some(key) => values.contains_key(&key),
        None => values.contains_key(&LongTermKey) || values.contains_key(&PeripheralKey),
    }
}

pub(super) fn normalize_key(input: &str) -> Result<String> {
    const FORMAT: &str = "Use 32 hex digits, like 0123456789ABCDEF0123456789ABCDEF.";
    let text = input.trim();
    let text = ["0x", "0X", "hex:"].iter().find_map(|p| text.strip_prefix(p)).unwrap_or(text);
    let mut hex = String::with_capacity(32);
    for c in text.chars().filter(|c| !matches!(c, ' ' | ':' | '-' | ',')) {
        ensure!(c.is_ascii_hexdigit(), FORMAT);
        hex.push(c.to_ascii_uppercase());
    }
    ensure!(hex.len() == 32, FORMAT);
    ensure!(
        hex.bytes().any(|b| b != b'0') && hex.bytes().any(|b| b != b'F'),
        "A pairing key cannot be all zeros or all ones."
    );
    Ok(hex)
}

pub(super) fn normalize_rand(value: &str) -> Result<String> {
    let number = match value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => value.parse(),
    };
    Ok(number.ok().context("Rand needs a whole number up to 0xFFFFFFFFFFFFFFFF.")?.to_string())
}

/// Enough of a key to tell two apart on a review screen.
pub(super) fn fingerprint(key: &str) -> String {
    match (key.get(..4), key.get(28..)) {
        (Some(head), Some(tail)) if key.len() == 32 => format!("{head}…{tail}"),
        _ => "Hidden".into(),
    }
}

/// Dependent fields mean nothing without their key.
pub(super) fn check_signing(values: &Values) -> Result<()> {
    for (key, parts) in Setting::SIGNING {
        ensure!(
            values.contains_key(&key) || !parts.iter().any(|part| values.contains_key(part)),
            "Set the {} or reset its counter and authentication too.",
            key.label().to_lowercase()
        );
    }
    Ok(())
}
