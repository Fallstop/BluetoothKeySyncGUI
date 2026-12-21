//! Strict allowlist of non-secret preferences. Rewriting a setting changes
//! only its own line. Unrecognized groups and pairing material stay verbatim.
use super::{BAD, Fields, MAX_INFO, display_name, parse};
use crate::{Address, Setting, SettingEdit, Settings, Values};
use Setting::*;
use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;

fn location(field: Setting) -> Option<(&'static str, &'static str)> {
    Some(match field {
        Alias => ("General", "Alias"),
        Name => ("General", "Name"),
        Trusted => ("General", "Trusted"),
        Blocked => ("General", "Blocked"),
        Wake => ("General", "WakeAllowed"),
        Bearer => ("General", "PreferredBearer"),
        LastBearer => ("General", "LastUsedBearer"),
        Icon => ("General", "Icon"),
        Class => ("General", "Class"),
        Appearance => ("General", "Appearance"),
        IdSource => ("DeviceID", "Source"),
        Vendor => ("DeviceID", "Vendor"),
        Product => ("DeviceID", "Product"),
        Version => ("DeviceID", "Version"),
        MinInterval => ("ConnectionParameters", "MinInterval"),
        MaxInterval => ("ConnectionParameters", "MaxInterval"),
        Latency => ("ConnectionParameters", "Latency"),
        Timeout => ("ConnectionParameters", "Timeout"),
        AddressType => ("General", "AddressType"),
        DeviceAddress | FriendlyName | LeName => return None,
    })
}

pub(super) fn read(fields: &Fields<'_>, duplicate: bool) -> Settings {
    let mut settings = Settings::default();
    if duplicate {
        settings.unavailable =
            Some("Linux has duplicate device settings. Check the saved record.".into());
    }
    for field in Setting::ALL {
        if Setting::LOCATION.contains(&field) {
            continue;
        }
        let Some(key) = location(field) else { continue };
        let Some(&value) = fields.get(&key) else { continue };
        let decoded = match field {
            Alias | Name => display_name(value),
            Class | Appearance => u32::from_str_radix(value.trim_start_matches("0x"), 16)
                .map(|n| n.to_string())
                .unwrap_or_default(),
            _ => field.normalize(value).unwrap_or_else(|_| crate::clean_name(value)),
        };
        settings.values.insert(field, decoded);
    }
    for (key, label) in [("Type", "Classic key type"), ("PINLength", "PIN length")] {
        if let Some(n) = fields.get(&("LinkKey", key)).and_then(|v| v.parse::<u8>().ok()) {
            settings.facts.push((label.into(), n.to_string()));
        }
    }
    settings
}

fn encode(field: Setting, text: &str) -> Result<String> {
    Ok(match field {
        Alias | Name => text.replace('\\', "\\\\"),
        Class => format!("0x{:06x}", text.parse::<u32>()?),
        Appearance => format!("0x{:04x}", text.parse::<u16>()?),
        _ => text.to_owned(),
    })
}

fn update(info: &mut String, edit: &SettingEdit) -> Result<()> {
    let (section, key) = location(edit.field).context(BAD)?;
    let eol = if info.contains("\r\n") { "\r\n" } else { "\n" };
    let mut inside = false;
    let mut offset = 0;
    let mut start = None;
    let mut span = None;
    for raw in info.split_inclusive('\n') {
        let line = raw.trim();
        if let Some(group) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            inside = group == section;
            if inside {
                ensure!(start.replace(offset + raw.len()).is_none(), "Duplicate Linux settings group.");
            }
        } else if inside && line.split_once('=').is_some_and(|(name, _)| name.trim() == key) {
            ensure!(span.replace(offset..offset + raw.len()).is_none(), BAD);
        }
        offset += raw.len();
    }
    match (span, &edit.value) {
        (Some(range), Some(v)) => {
            let raw = &info[range.clone()];
            let left = range.start + raw.find('=').context(BAD)? + 1;
            let right = range.start + raw.trim_end_matches(['\r', '\n']).len();
            info.replace_range(left..right, &encode(edit.field, v)?);
        }
        (Some(range), None) => info.replace_range(range, ""),
        (None, None) => anyhow::bail!(BAD),
        (None, Some(v)) => {
            let value = encode(edit.field, v)?;
            let at = start.unwrap_or(info.len());
            let mut line = String::new();
            if at != 0 && !info[..at].ends_with('\n') {
                line.push_str(eol);
            }
            if start.is_none() {
                line.push_str(&format!("[{section}]{eol}"));
            }
            line.push_str(&format!("{key}={value}{eol}"));
            info.insert_str(at, &line);
        }
    }
    Ok(())
}

// BlueZ uses the presence of the group to detect a saved configuration.
// A full reset removes its empty header. Comments and future fields survive.
fn remove_empty_group(info: &mut String, name: &str) {
    let mut span = None;
    let mut offset = 0;
    for raw in info.split_inclusive('\n') {
        let line = raw.trim();
        if let Some(group) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            if span.is_some() {
                break;
            }
            if group == name {
                span = Some(offset..offset + raw.len())
            }
        } else if span.is_some() && !line.is_empty() && !line.starts_with(['#', ';']) {
            return;
        }
        offset += raw.len();
    }
    if let Some(range) = span {
        info.replace_range(range, "");
    }
}

pub(in crate::engine) fn apply(
    info: &str,
    address: Address,
    edits: &[&SettingEdit],
    expected: &Values,
) -> Result<Zeroizing<Vec<u8>>> {
    let before = parse(info, address)?.context(BAD)?;
    let mut after = Zeroizing::new(String::with_capacity(info.len() + edits.len() * 512));
    after.push_str(info);
    let mut random = before.random;
    for edit in edits {
        if edit.field == DeviceAddress {
            continue;
        }
        if edit.field == AddressType {
            random = Some(edit.value.as_deref() == Some("static"));
        }
        update(&mut after, edit)?;
    }
    for (keys, group) in [(Setting::TIMING, "ConnectionParameters"), (Setting::HARDWARE, "DeviceID")] {
        if edits.iter().any(|e| keys.contains(&e.field))
            && !keys.iter().any(|k| expected.contains_key(k))
        {
            remove_empty_group(&mut after, group);
        }
    }
    ensure!(after.len() <= MAX_INFO as usize, BAD);
    let result = parse(&after, address)?.context(BAD)?;
    ensure!(
        result.settings.values == *expected
            && result.classic == before.classic
            && result.le == before.le
            && result.identity == before.identity
            && result.random == random
            && result.peripheral_only == before.peripheral_only
            && result.settings.facts == before.settings.facts,
        super::super::VERIFY
    );
    Ok(Zeroizing::new(after.as_bytes().to_vec()))
}
