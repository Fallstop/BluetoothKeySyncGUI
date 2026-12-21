//! Where bluetoothd keeps each pairing field. The peripheral long-term key
//! has two section names: newer daemons read the first, older ones the second.
use super::{Fields, ROLES};
use crate::{Setting, Setting::*, Values, decode_hex};

const PERIPHERAL: &[&str] = &[ROLES[1], ROLES[2]];
pub(super) const SECTIONS: [&str; 7] = [
    "LinkKey",
    ROLES[0],
    ROLES[1],
    ROLES[2],
    "IdentityResolvingKey",
    "LocalSignatureKey",
    "RemoteSignatureKey",
];

pub(super) fn location(field: Setting) -> Option<(&'static [&'static str], &'static str)> {
    Some(match field {
        LinkKey => (&["LinkKey"], "Key"),
        LinkKeyType => (&["LinkKey"], "Type"),
        PinLength => (&["LinkKey"], "PINLength"),
        LongTermKey => (&[ROLES[0]], "Key"),
        KeySize => (&[ROLES[0]], "EncSize"),
        Ediv => (&[ROLES[0]], "EDiv"),
        Rand => (&[ROLES[0]], "Rand"),
        LeSecurity => (&[ROLES[0]], "Authenticated"),
        PeripheralKey => (PERIPHERAL, "Key"),
        PeripheralKeySize => (PERIPHERAL, "EncSize"),
        PeripheralEdiv => (PERIPHERAL, "EDiv"),
        PeripheralRand => (PERIPHERAL, "Rand"),
        PeripheralSecurity => (PERIPHERAL, "Authenticated"),
        IdentityKey => (&["IdentityResolvingKey"], "Key"),
        LocalCsrk => (&["LocalSignatureKey"], "Key"),
        LocalCounter => (&["LocalSignatureKey"], "Counter"),
        LocalAuthenticated => (&["LocalSignatureKey"], "Authenticated"),
        RemoteCsrk => (&["RemoteSignatureKey"], "Key"),
        RemoteCounter => (&["RemoteSignatureKey"], "Counter"),
        RemoteAuthenticated => (&["RemoteSignatureKey"], "Authenticated"),
        _ => return None,
    })
}

fn decode(field: Setting, value: &str) -> Option<String> {
    let text = match field {
        // Older daemons wrote the random number as little-endian hex bytes.
        Rand | PeripheralRand => match value.strip_prefix("0x") {
            Some(hex) => u64::from_le_bytes(decode_hex(hex)?).to_string(),
            None => value.to_owned(),
        },
        LeSecurity | PeripheralSecurity => match value {
            "true" => "1".into(),
            "false" => "0".into(),
            other => other.to_owned(),
        },
        _ => value.to_owned(),
    };
    field.normalize(&text).ok()
}

/// A field that does not parse is left out, and the record's own checks
/// decide whether the pairing is still usable.
pub(super) fn read(fields: &Fields<'_>) -> Values {
    let mut values = Values::new();
    for field in Setting::KEYS {
        let Some((sections, name)) = location(field) else { continue };
        let saved = sections.iter().find_map(|section| fields.get(&(*section, name)));
        if let Some(text) = saved.and_then(|value| decode(field, value)) {
            values.insert(field, text);
        }
    }
    values
}
