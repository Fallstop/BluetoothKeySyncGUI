//! Pairing values on one controller. A Classic key is a value named by the
//! device address. Low Energy fields are values in a subkey of that name.
use super::{BAD_RECORD, CONFLICT, Windows, find};
use crate::{
    Id, Setting,
    Setting::*,
    SettingEdit, Values, clean_name,
    engine::{
        bond::Secret,
        regf::{Editor, Field, Value},
    },
};
use anyhow::{Context, Result, ensure};

const FIELDS: [(Setting, &str); 10] = [
    (LongTermKey, "LTK"),
    (KeySize, "KeyLength"),
    (Ediv, "EDIV"),
    (Rand, "ERand"),
    (IdentityKey, "IRK"),
    (AuthRequest, "AuthReq"),
    (LocalCsrk, "CSRK"),
    (LocalCounter, "OutboundSignCounter"),
    (RemoteCsrk, "CSRKInbound"),
    (RemoteCounter, "InboundSignCounter"),
];
const MAX_FACTS: usize = 16;
// Already shown as the device address and its type.
const LOCATION: [&str; 2] = ["Address", "AddressType"];

fn integer(value: &Value<'_>) -> Option<u64> {
    match value.kind {
        4 => Some(u32::from_le_bytes(value.data.try_into().ok()?).into()),
        3 | 11 => Some(u64::from_le_bytes(value.data.try_into().ok()?)),
        _ => None,
    }
}

/// Named fields become editable values. Other numbers are listed read-only,
/// and unrecognized binary data is never shown.
pub(super) fn read(values: &[Value<'_>], keys: &mut Values, facts: &mut Vec<(String, String)>) {
    for value in values {
        let Some(&(field, _)) = FIELDS.iter().find(|(_, name)| value.name.eq_ignore_ascii_case(name))
        else {
            let known = LOCATION.iter().any(|name| value.name.eq_ignore_ascii_case(name));
            if let Some(number) = integer(value).filter(|_| !known && facts.len() < MAX_FACTS) {
                let text = if value.kind == 4 { number.to_string() } else { format!("0x{number:X}") };
                facts.push((clean_name(&value.name), text));
            }
            continue;
        };
        let text = if field.is_secret() {
            let bytes = value.data.try_into().ok().filter(|_| value.kind == 3);
            bytes.and_then(|bytes| Secret::new(bytes).ok()).map(|key| key.hex())
        } else {
            integer(value).map(|number| number.to_string())
        };
        if let Some(text) = text.and_then(|text| field.normalize(&text).ok()) {
            keys.insert(field, text);
        }
    }
}

// Keep the type Windows chose. A new counter or random number is 64-bit.
fn encode<'a>(field: Setting, name: &'a str, text: &str, old: Option<&Value<'_>>) -> Result<Field<'a>> {
    if field.is_secret() {
        return Ok(Field::binary(name, &Secret::parse(text)?.0));
    }
    let number: u64 = text.parse()?;
    let wide = matches!(field, Rand | LocalCounter | RemoteCounter);
    Ok(match old.map(|value| (value.kind, value.data.len())) {
        Some((3, 8)) => Field::binary(name, &number.to_le_bytes()),
        Some((11, 8)) => Field::large(name, number),
        Some((4, 4)) => Field::number(name, number.try_into()?),
        None if wide => Field::large(name, number),
        None => Field::number(name, number.try_into()?),
        _ => anyhow::bail!(BAD_RECORD),
    })
}

impl Windows {
    /// The one controller key that holds this device's value or subkey.
    fn located(&self, editor: &Editor<'_>, id: Id, classic: bool) -> Result<String> {
        let address = id.address.compact();
        let mut found = None;
        for service in ["BTHPORT", "BTHLE"] {
            let path = self.controller_path(id, service);
            let view = editor.view();
            let Some(node) = view.open(&path)? else { continue };
            let present = if classic {
                find(&node.values()?, &address).is_some()
            } else {
                node.child(&address)?.is_some()
            };
            if present {
                ensure!(found.replace(path).is_none(), CONFLICT);
            }
        }
        found.context(BAD_RECORD)
    }

    /// A record's keys as the staged hive holds them now.
    pub(in crate::engine) fn staged(&self, editor: &Editor<'_>, id: Id) -> Result<Values> {
        let address = id.address.compact();
        let mut keys = Values::new();
        let view = editor.view();
        for service in ["BTHPORT", "BTHLE"] {
            let Some(node) = view.open(&self.controller_path(id, service))? else { continue };
            let link = find(&node.values()?, &address).and_then(|v| v.data.try_into().ok());
            if let Some(key) = link.and_then(|bytes| Secret::new(bytes).ok()) {
                keys.insert(LinkKey, key.hex());
            }
            if let Some(child) = node.child(&address)? {
                read(&child.values()?, &mut keys, &mut Vec::new());
            }
        }
        Ok(keys)
    }

    pub(in crate::engine) fn keys(
        &self,
        editor: &mut Editor<'_>,
        id: Id,
        changes: &[&SettingEdit],
    ) -> Result<()> {
        let address = id.address.compact();
        for edit in changes {
            if edit.field == LinkKey {
                let key = Secret::parse(edit.value.as_deref().context(BAD_RECORD)?)?;
                let path = self.located(editor, id, true)?;
                editor.values(&path, &[Field::binary(&address, &key.0)], Some(&address))?;
                continue;
            }
            let (_, name) = FIELDS
                .iter()
                .find(|(field, _)| *field == edit.field)
                .context("Unsupported Windows pairing field.")?;
            let path = format!(r"{}\{address}", self.located(editor, id, false)?);
            let view = editor.view();
            let values = view.open(&path)?.context(BAD_RECORD)?.values()?;
            let old = find(&values, name);
            let mut add = Vec::new();
            if let Some(text) = &edit.value {
                add.push(encode(edit.field, name, text, old)?);
            }
            ensure!(old.is_some() || !add.is_empty(), BAD_RECORD);
            let remove = old.map(|_| *name);
            editor.values(&path, &add, remove)?;
        }
        Ok(())
    }
}
