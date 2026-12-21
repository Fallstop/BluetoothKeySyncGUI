//! Windows stores these names and display hints in the address-wide Devices
//! cache. Never treat a pairing key path or a caller-provided name as a field.
use super::{Windows, display_name, find, number};
use crate::{
    Id, Setting, SettingEdit, Settings, clean_name,
    engine::regf::{Editor, Field, Value},
};
use Setting::*;
use anyhow::{Context, Result, ensure};

pub(super) fn label(key: Setting) -> Option<&'static str> {
    Some(match key {
        Name => "Name",
        FriendlyName => "FriendlyName",
        LeName => "LEName",
        Class => "COD",
        Appearance => "LEAppearance",
        _ => return None,
    })
}

pub(super) fn read(cache: &[Value<'_>]) -> Settings {
    let mut result = Settings::default();
    for field in [Name, FriendlyName, LeName, Class, Appearance] {
        let Some(value) = label(field).and_then(|key| find(cache, key)) else { continue };
        let text = if matches!(field, Class | Appearance) {
            number(value).ok().map(|n| n.to_string())
        } else if matches!(value.kind, 1 | 3) {
            display_name(value).map(|name| clean_name(&name))
        } else {
            None
        };
        if let Some(text) = text {
            result.values.insert(field, text);
        } else {
            result.unavailable = Some("Windows uses an unsupported device cache format.".into());
        }
    }
    result
}

impl Windows {
    pub(in crate::engine) fn preferences(
        &self,
        editor: &mut Editor<'_>,
        id: Id,
        changes: &[&SettingEdit],
    ) -> Result<()> {
        let base = self.parameters("BTHPORT");
        let folder = format!(r"{base}\Devices");
        let address = id.address.compact();
        let path = format!(r"{folder}\{address}");
        if editor.view().open(&folder)?.is_none() {
            editor.child(&base, "Devices", true)?;
        }
        if editor.view().open(&path)?.is_none() {
            editor.child(&folder, &address, true)?;
        }

        for edit in changes {
            let key = label(edit.field).context("Unsupported Windows setting.")?;
            let view = editor.view();
            let cache = view.open(&path)?.context(super::BAD_RECORD)?.values()?;
            let old = find(&cache, key);
            let mut add = Vec::new();
            if let Some(text) = &edit.value {
                let field = match edit.field {
                    Class | Appearance => Field::number(key, text.parse()?),
                    _ => {
                        let kind =
                            old.map_or(if edit.field == FriendlyName { 1 } else { 3 }, |v| v.kind);
                        let wide = kind != 3
                            || old.is_some_and(|v| {
                                v.data.strip_suffix(&[0]).unwrap_or(v.data).contains(&0)
                            });
                        if wide {
                            Field::wide(key, text, kind)?
                        } else {
                            let mut bytes = text.as_bytes().to_vec();
                            if old.is_none_or(|v| v.data.ends_with(&[0])) {
                                bytes.push(0);
                            }
                            Field::binary(key, &bytes)
                        }
                    }
                };
                add.push(field);
            }
            ensure!(old.is_some() || !add.is_empty(), super::BAD_RECORD);
            let remove = old.map(|_| key);
            editor.values(&path, &add, remove)?;
        }
        Ok(())
    }
}
