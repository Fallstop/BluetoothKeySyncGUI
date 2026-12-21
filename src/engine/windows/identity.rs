//! Correct the *saved* remote address on one controller. Keep every existing
//! pairing payload and all unrelated cache data, including unknown fields.
use super::{BAD_RECORD, Windows, find, number};
use crate::{
    Id,
    engine::regf::{Editor, Field},
};
use anyhow::{Context, Result, ensure};

const OCCUPIED: &str = "Windows already has data at this address.";
const MISMATCH: &str = "Windows stores a different address here. Check the device in Windows.";

// Some Bluetooth drivers mirror the address in the LE record or the device
// cache. Only update a mirror if it already represents this same address.
fn mirrors(
    editor: &mut Editor<'_>,
    path: &str,
    from: Id,
    to: Id,
    kind: Option<bool>,
    cache: bool,
) -> Result<()> {
    if from != to {
        for name in ["Address", "LEAddress"] {
            let view = editor.view();
            let values = view.open(path)?.context(BAD_RECORD)?.values()?;
            if let Some(field) = find(&values, name) {
                ensure!(field.data == from.address.number().to_le_bytes(), MISMATCH);
                let new = match field.kind {
                    11 => Field::large(name, to.address.number()),
                    3 => Field::binary(name, &to.address.number().to_le_bytes()),
                    _ => anyhow::bail!(MISMATCH),
                };
                editor.values(path, &[new], Some(name))?;
            }
        }
    }
    if let Some(random) = kind {
        let name = if cache { "LEAddressType" } else { "AddressType" };
        let view = editor.view();
        let values = view.open(path)?.context(BAD_RECORD)?.values()?;
        let existing = find(&values, name);
        if let Some(field) = existing {
            ensure!(number(field)? <= 1, MISMATCH);
        }
        if cache || existing.is_some() {
            editor.values(path, &[Field::number(name, u32::from(random))], existing.map(|_| name))?;
        }
    }
    Ok(())
}

impl Windows {
    pub(in crate::engine) fn correct_address(
        &self,
        editor: &mut Editor<'_>,
        from: Id,
        to: Id,
        kind: Option<bool>,
    ) -> Result<()> {
        ensure!(from.adapter == to.adapter, BAD_RECORD);
        let before = self.inventory.entries.get(&from).context(BAD_RECORD)?;
        ensure!(before.issue.is_none() && before.settings.unavailable.is_none(), BAD_RECORD);
        if from != to {
            ensure!(
                !self.slots.keys().any(|d| d.address == to.address)
                    && !self.cache.contains_key(&to.address),
                OCCUPIED
            );
        }
        let old = from.address.compact();
        let new = to.address.compact();
        let mut found_classic = false;
        let mut found_le = false;
        for service in ["BTHPORT", "BTHLE"] {
            let path = self.controller_path(from, service);
            let view = editor.view();
            let Some(key) = view.open(&path)? else { continue };
            let classic = find(&key.values()?, &old).is_some();
            let le = key.child(&old)?.is_some();
            if classic {
                ensure!(!found_classic, BAD_RECORD);
                found_classic = true;
                if from != to {
                    editor.rename_address(&path, from.address, to.address, true)?;
                }
            }
            if le {
                ensure!(!found_le, BAD_RECORD);
                found_le = true;
                mirrors(editor, &format!(r"{path}\{old}"), from, to, kind, false)?;
                if from != to {
                    editor.rename_address(&path, from.address, to.address, false)?;
                }
            }
        }
        ensure!(
            found_classic == before.classic.is_some() && found_le == before.le.is_some(),
            BAD_RECORD
        );
        let base = self.parameters("BTHPORT");
        let folder = format!(r"{base}\Devices");
        let path = format!(r"{folder}\{old}");
        if from != to {
            ensure!(editor.view().open(&format!(r"{folder}\{new}"))?.is_none(), OCCUPIED);
        }
        if kind.is_some() && editor.view().open(&path)?.is_none() {
            if editor.view().open(&folder)?.is_none() {
                editor.child(&base, "Devices", true)?;
            }
            editor.child(&folder, &old, true)?;
        }
        if editor.view().open(&path)?.is_some() {
            mirrors(editor, &path, from, to, kind, true)?;
            if from != to {
                editor.rename_address(&folder, from.address, to.address, false)?;
            }
        }
        Ok(())
    }
}
