//! Preserve fields outside the selected changes, including unknown groups,
//! signing counters, comments and line endings.
mod keys;
mod preferences;
pub(super) use preferences::apply as apply_settings;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs::{self, File},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use rustix::{fs::OFlags, process::geteuid};
use zeroize::Zeroizing;

use super::bond::{Bond, Inventory, Le, Secret};
use crate::{Address, Change, Id, decode_hex};

const MAX_INFO: u64 = 1024 * 1024;
const BAD: &str = "The Linux pairing record is incomplete.";
const UNSAFE: &str = "Check ownership and permissions of the Bluetooth folder.";
const ROLES: [&str; 3] = ["LongTermKey", "PeripheralLongTermKey", "SlaveLongTermKey"];
type Fields<'a> = BTreeMap<(&'a str, &'a str), &'a str>;

fn properties(info: &str) -> impl Iterator<Item = (&str, &str, &str)> {
    let mut section = "";
    info.lines().filter_map(move |line| {
        let line = line.trim();
        if line.starts_with(['#', ';']) {
            return None;
        }
        if let Some(header) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            section = header;
            return None;
        }
        let (name, value) = line.split_once('=')?;
        Some((section, name.trim(), value.trim()))
    })
}

// bluetoothd reads names and aliases as GKeyFile strings. Decode escapes
// exactly once so that e.g. a literal backslash survives a round trip.
fn display_name(value: &str) -> String {
    let mut name = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            name.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => name.push('\\'),
            Some('s' | 'r' | 'n' | 't') => name.push(' '),
            other => {
                name.push('\\');
                name.extend(other);
            }
        }
    }
    crate::clean_name(&name)
}

fn parse_le(fields: &Fields<'_>, role: &str) -> Result<Le> {
    let get = |name| fields.get(&(role, name)).copied().context(BAD);
    let rand = get("Rand")?;
    let auth = match get("Authenticated")? {
        "true" => 1,
        "false" => 0,
        v => v.parse::<u8>()?,
    };
    let size = get("EncSize")?.parse()?;
    ensure!(auth <= 3 && (7..=16).contains(&size), BAD);
    Ok(Le {
        key: Secret::parse(get("Key")?)?,
        ediv: get("EDiv")?.parse()?,
        rand: match rand.strip_prefix("0x") {
            Some(hex) => u64::from_le_bytes(decode_hex(hex).context(BAD)?),
            None => rand.parse()?,
        },
        size,
        auth: Some(auth),
    })
}

pub(super) fn parse(info: &str, address: Address) -> Result<Option<Bond>> {
    let mut fields = Fields::new();
    let mut duplicate = false;
    for (section, name, value) in properties(info) {
        let previous = fields.insert((section, name), value);
        if matches!(section, "General" | "DeviceID" | "ConnectionParameters") && previous.is_some() {
            duplicate = true;
        }
        if keys::SECTIONS.contains(&section) {
            ensure!(previous.is_none(), "Duplicate Linux pairing field");
        }
    }
    let get = |section, field| fields.get(&(section, field)).copied().filter(|v| !v.is_empty());
    let hex = |name| u32::from_str_radix(get("General", name)?.trim_start_matches("0x"), 16).ok();
    let mut bond = Bond {
        settings: preferences::read(&fields, duplicate),
        name: display_name(
            get("General", "Name").or_else(|| get("General", "Alias")).unwrap_or_default(),
        ),
        icon: get("General", "Icon").map(str::to_owned),
        class: hex("Class").filter(|v| *v <= 0xffffff),
        appearance: hex("Appearance").and_then(|v| v.try_into().ok()),
        peripheral_only: get("LongTermKey", "Key").is_none()
            && ROLES[1..].iter().any(|role| get(role, "Key").is_some()),
        classic: get("LinkKey", "Key").map(Secret::parse).transpose()?,
        identity: get("IdentityResolvingKey", "Key").map(Secret::parse).transpose()?,
        random: match get("General", "AddressType") {
            Some("static" | "random") => Some(true),
            Some("public") => Some(false),
            _ => None,
        },
        keys: keys::read(&fields),
        ..Bond::default()
    };
    if bond.classic.is_some() && get("LinkKey", "Type").and_then(|v| v.parse::<u8>().ok()) == Some(3) {
        bond.issue = Some("Linux has a debug pairing. Pair the device again.");
    }
    if fields.keys().any(|&(section, _)| section == "LinkKey") && bond.classic.is_none() {
        bond.issue = Some(BAD);
    }
    for role in ROLES {
        if !fields.keys().any(|&(section, _)| section == role) {
            continue;
        }
        let le = parse_le(&fields, role)?;
        if let Some(existing) = &bond.le {
            if existing != &le {
                bond.issue = Some("Linux has different Low Energy role keys. Pair the device again.");
            }
        } else {
            bond.le = Some(le);
        }
    }
    if bond.le.is_some() && bond.random == Some(true) && !address.is_static() {
        bond.issue = Some("Linux only has a temporary address. Pair again in Linux.");
    }
    if (bond.classic.is_some() || bond.le.is_some())
        && matches!(get("General", "Blocked"), Some("true" | "1"))
    {
        bond.issue = Some("This device is blocked in Linux. Check Bluetooth settings first.");
    }
    Ok((bond.classic.is_some() || bond.le.is_some() || bond.issue.is_some()).then_some(bond))
}

fn initial_properties(source: &Bond) -> Result<String> {
    let mut info = String::from("[General]\n");
    let name = crate::clean_name(&source.name).replace('\\', "\\\\");
    if !name.is_empty() {
        writeln!(info, "Name={name}")?;
    }
    if let Some(class) = source.class {
        writeln!(info, "Class=0x{class:06x}")?;
    }
    if let Some(appearance) = source.appearance {
        writeln!(info, "Appearance=0x{appearance:04x}")?;
    }
    info.push_str("SupportedTechnologies=");
    if source.classic.is_some() {
        info.push_str("BR/EDR;");
    }
    if source.le.is_some() {
        info.push_str("LE;");
    }
    info.push_str("\nTrusted=false\nBlocked=false\n");
    if source.le.is_some() {
        let kind = if source.random.context("The saved LE address type is unknown.")? {
            "static"
        } else {
            "public"
        };
        writeln!(info, "AddressType={kind}")?;
    }
    Ok(info)
}

pub(super) fn preview(source: &Bond, id: Id) -> Result<crate::Device> {
    let info = initial_properties(source)?;
    let fields = properties(&info).map(|(group, key, value)| ((group, key), value)).collect();
    let mut device = source.device(id);
    device.settings = preferences::read(&fields, false);
    device.icon = None;
    Ok(device)
}

/// Match bluetoothd's device storage representation. Reuse the update writer
/// for secret values, so only one code path formats the pairing material.
pub(super) fn create(source: &Bond) -> Result<Zeroizing<String>> {
    ensure!(source.issue.is_none() && (source.classic.is_some() || source.le.is_some()), BAD);
    let mut info = initial_properties(source)?;
    let mut changes = Vec::new();
    if source.classic.is_some() {
        // Windows does not record the negotiated HCI key type alongside its
        // Classic value. Never assert MITM protection or a verified PIN.
        info.push_str("\n[LinkKey]\nKey=_\nType=4\nPINLength=0\n");
        changes.push(Change::Classic);
    }
    if let Some(le) = &source.le {
        // Windows AuthReq describes *requested* protection. Use only an
        // explicit Authenticated flag as evidence of authentication.
        let secure = le.rand == 0 && le.ediv == 0 && le.size == 16;
        let ty = le.auth.unwrap_or(0) | if secure { 2 } else { 0 };
        // A record saved from a file can hold only the peripheral-role key.
        let groups = if source.peripheral_only { &ROLES[1..] } else { &ROLES[..1] };
        for group in groups {
            writeln!(
                info,
                "\n[{group}]\nKey=_\nAuthenticated={ty}\nEncSize={}\nEDiv=_\nRand=_",
                le.size
            )?;
        }
        changes.push(Change::LowEnergy);
        if source.identity.is_some() {
            info.push_str("\n[IdentityResolvingKey]\nKey=_\n");
            changes.push(Change::Identity);
        }
    }
    updated(&info, source, &changes)
}

/// BlueZ sometimes retains an unpaired device's local metadata. Preserve
/// those preferences, including any alias, and append only the missing
/// fields. Unknown pairing sections and explicitly blocked devices stop here.
pub(super) fn complete_metadata(info: &str, source: &Bond) -> Result<Zeroizing<String>> {
    const OCCUPIED: &str = "Linux already has device data at this address. Check Bluetooth settings.";
    let mut start = None;
    let mut offset = 0;
    for line in info.split_inclusive('\n') {
        offset += line.len();
        let s = line.trim();
        if s.is_empty() || s.starts_with(['#', ';']) {
            continue;
        }
        if s == "[General]" {
            ensure!(start.replace(offset).is_none(), OCCUPIED);
        } else if s.starts_with('[') {
            ensure!(
                matches!(s, "[DeviceID]" | "[ConnectionParameters]" | "[ServiceChanged]"),
                OCCUPIED
            );
        } else {
            ensure!(s.contains('='), OCCUPIED);
        }
    }
    let start = start.context(OCCUPIED)?;
    let mut fields = BTreeMap::new();
    for (group, key, value) in properties(info) {
        if group == "General" {
            ensure!(fields.insert(key, value).is_none(), OCCUPIED);
        }
    }
    ensure!(
        matches!(fields.get("Blocked"), None | Some(&"false") | Some(&"0")),
        "This device is blocked in Linux. Check Bluetooth settings first."
    );
    if let Some(tech) = fields.get("SupportedTechnologies") {
        let has = |name| tech.split(';').any(|t| t == name);
        ensure!(
            (source.le.is_none() || has("LE")) && (source.classic.is_none() || has("BR/EDR")),
            OCCUPIED
        );
    }
    if let Some(&kind) = fields.get("AddressType")
        && source.le.is_some()
    {
        ensure!(
            matches!(
                (source.random, kind),
                (Some(true), "static" | "random") | (Some(false), "public")
            ),
            OCCUPIED
        );
    }
    let generated = create(source)?;
    let (general, groups) = generated.split_once("\n\n").context(BAD)?;
    let mut merged = Zeroizing::new(String::with_capacity(info.len() + generated.len() + 3));
    merged.push_str(&info[..start]);
    if !merged.ends_with('\n') {
        merged.push('\n');
    }
    for line in general.lines().skip(1) {
        let (key, _) = line.split_once('=').context(BAD)?;
        if !fields.contains_key(key) {
            writeln!(&mut *merged, "{line}")?;
        }
    }
    merged.push_str(&info[start..]);
    if !merged.ends_with('\n') {
        merged.push('\n');
    }
    merged.push('\n');
    merged.push_str(groups);
    Ok(merged)
}

pub(super) fn updated(info: &str, source: &Bond, changes: &[Change]) -> Result<Zeroizing<String>> {
    let mut edits = Vec::new();
    for (section, name, value) in properties(info) {
        let mut replacement = Zeroizing::new(String::new());
        let new_key = match (section, name) {
            ("LinkKey", "Key") if changes.contains(&Change::Classic) => source.classic.as_ref(),
            ("IdentityResolvingKey", "Key") if changes.contains(&Change::Identity) => {
                source.identity.as_ref()
            }
            (role, _) if ROLES.contains(&role) && changes.contains(&Change::LowEnergy) => {
                let le = source.le.as_ref().context(BAD)?;
                match name {
                    "Key" => Some(&le.key),
                    "EDiv" => {
                        write!(&mut *replacement, "{}", le.ediv)?;
                        None
                    }
                    "Rand" => {
                        write!(&mut *replacement, "{}", le.rand)?;
                        None
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        if let Some(key) = new_key {
            for byte in &key.0 {
                write!(&mut *replacement, "{byte:02X}")?;
            }
        }
        ensure!(!replacement.is_empty(), BAD);
        let start = value.as_ptr() as usize - info.as_ptr() as usize;
        edits.push((start..start + value.len(), replacement));
    }
    let mut output = Zeroizing::new(info.to_owned());
    for (range, replacement) in edits.into_iter().rev() {
        output.replace_range(range, &replacement);
    }
    Ok(output)
}

pub(super) fn trusted_dir(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_dir() && meta.uid() == geteuid().as_raw() && meta.mode() & 0o022 == 0, UNSAFE);
    Ok(())
}

pub(super) fn device_path(root: &Path, id: Id) -> PathBuf {
    root.join(id.adapter.to_string()).join(id.address.to_string())
}

pub(super) fn read_info(root: &Path, id: Id) -> Result<Zeroizing<String>> {
    let dir = device_path(root, id);
    trusted_dir(root)?;
    trusted_dir(dir.parent().context(UNSAFE)?)?;
    trusted_dir(&dir)?;
    let mut input = File::options()
        .read(true)
        .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
        .open(dir.join("info"))?;
    let m = input.metadata()?;
    ensure!(
        m.is_file()
            && m.nlink() == 1
            && m.uid() == geteuid().as_raw()
            && m.mode() & 0o022 == 0
            && m.len() <= MAX_INFO,
        UNSAFE
    );
    let mut info = Zeroizing::new(String::new());
    (&mut input).take(MAX_INFO + 1).read_to_string(&mut info)?;
    ensure!(info.len() as u64 <= MAX_INFO, BAD);
    Ok(info)
}

fn directories(dir: &Path) -> Result<Vec<Address>> {
    trusted_dir(dir)?;
    let mut addresses = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(address) = name.parse::<Address>() else { continue };
        if address.to_string() == name && entry.file_type()?.is_dir() {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

pub(super) fn inventory(root: &Path) -> Result<Inventory> {
    let mut result = Inventory::default();
    for adapter in directories(root)
        .context("Could not open the Linux Bluetooth folder. Check that BlueZ is installed.")?
    {
        result.adapters.insert(adapter);
        for address in directories(&root.join(adapter.to_string()))? {
            let id = Id { adapter, address };
            let Ok(info) = read_info(root, id) else {
                result.skipped += 1;
                continue;
            };
            let bond = parse(&info, address).unwrap_or_else(|_| {
                Some(Bond {
                    name: properties(&info)
                        .find(|(group, key, _)| *group == "General" && *key == "Name")
                        .map(|(_, _, value)| value.to_string())
                        .unwrap_or_default(),
                    issue: Some(BAD),
                    settings: crate::Settings { unavailable: Some(BAD.into()), ..Default::default() },
                    ..Bond::default()
                })
            });
            result.revisions.insert(id, super::store::digest(info.as_bytes()));
            if let Some(bond) = bond {
                result.entries.insert(id, bond);
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Setting;
    const LE: &str = "Key=01010101010101010101010101010101\nAuthenticated=3\nEncSize=16\nEDiv=0\nRand=0x01000000000000FF\n";

    #[test]
    fn legacy_aliases_stay_consistent_and_preserve_other_bytes() {
        let address = "CA:20:30:40:50:60".parse().unwrap();
        let config = format!("[General]\nName=耳机\nTrusted=true\n[PeripheralLongTermKey]\n{LE}[SlaveLongTermKey]\n{LE}# example\n[RemoteSignatureKey]\nCounter=34\n").replace('\n', "\r\n");
        let mut b = parse(&config, address).unwrap().unwrap();
        let le = b.le.as_mut().unwrap();
        assert_eq!(le.auth, Some(3));
        assert_eq!(le.rand, 0xff00_0000_0000_0001);
        le.key = Secret([2; 16]);
        le.rand = u64::MAX;
        let edited = updated(&config, &b, &[Change::LowEnergy]).unwrap();
        assert_eq!(
            *edited,
            config
                .replace(&"01".repeat(16), &"02".repeat(16))
                .replace("0x01000000000000FF", &u64::MAX.to_string())
        );
        let saved = parse(&edited, address).unwrap().unwrap();
        assert!(saved.le == b.le);
        assert_eq!(saved.keys[&Setting::PeripheralKey], "02".repeat(16));
        assert_eq!(saved.keys[&Setting::PeripheralRand], u64::MAX.to_string());
        assert!(!saved.keys.contains_key(&Setting::LongTermKey));
    }

    #[test]
    fn distinct_roles_are_never_flattened() {
        let address = "CA:20:30:40:50:60".parse().unwrap();
        let config =
            format!("[LongTermKey]\n{LE}[SlaveLongTermKey]\n{}", LE.replace("EDiv=0", "EDiv=2"));
        assert!(parse(&config, address).unwrap().unwrap().issue.is_some());
        assert!(parse(&format!("[LongTermKey]\n{LE}Rand=42\n"), address).is_err());
        assert!(parse("[General]\nName=Discovered only", address).unwrap().is_none());
        assert!(parse("[LinkKey]\nKey=bad", address).is_err());
    }
}
