//! Build a pairing from a reviewed file record. The record supplies values
//! only. Paths, registry names and file layout come from the same writers as
//! an addition copied from the other system.
use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;

use super::{
    Engine, STALE, VERIFY, bluez,
    bond::Bond,
    directory,
    manage::can_import,
    regf::Editor,
    store::{Edit, Target, digest},
};
use crate::{Creation, Direction, Setting, SettingEdit, Values};

fn edits(creation: &Creation, current: &Values) -> Vec<SettingEdit> {
    let set = creation
        .values
        .iter()
        .filter(|(field, value)| {
            !Setting::LOCATION.contains(field) && current.get(field) != Some(value)
        })
        .map(|(&field, value)| (field, Some(value.clone())));
    let reset =
        creation.resets.iter().filter(|field| current.contains_key(field)).map(|&field| (field, None));
    set.chain(reset)
        .map(|(field, value)| SettingEdit { id: creation.id, target: creation.target, field, value })
        .collect()
}

/// Every requested field was saved, and no key appeared that was not asked for.
pub(super) fn matches(creation: &Creation, source: &Bond, saved: &Bond, preferences: bool) -> bool {
    let (wanted, keys) = crate::split(creation.values.clone());
    let holds = |have: &Values, want: &Values| want.iter().all(|(k, v)| have.get(k) == Some(v));
    holds(&saved.keys, &keys)
        && saved.keys.keys().all(|field| !field.is_secret() || keys.contains_key(field))
        && (!preferences
            || holds(&saved.settings.values, &wanted)
                && !creation.resets.iter().any(|field| saved.settings.values.contains_key(field)))
        && saved.classic == source.classic
        && saved.identity == source.identity
        && saved.le.as_ref().map(|le| &le.key) == source.le.as_ref().map(|le| &le.key)
        && saved.random.is_none_or(|random| Some(random) == source.random)
}

impl Engine {
    /// One bond per queued creation, in order.
    pub(super) fn created(&self, creations: &[Creation]) -> Result<Vec<Bond>> {
        creations.iter().map(Bond::from_creation).collect()
    }

    pub(super) fn create_linux(&self, creation: &Creation, source: &Bond) -> Result<Edit> {
        let id = creation.id;
        can_import(source, id, &self.linux)?;
        // BlueZ can keep a nameplate for a device it is no longer paired with.
        let before = match self.linux.revisions.get(&id) {
            Some(revision) => {
                let info = bluez::read_info(&self.site.root, id)?;
                ensure!(digest(info.as_bytes()) == *revision, STALE);
                Some(info)
            }
            None => {
                directory::available(&self.site.root, id)?;
                None
            }
        };
        let info = match &before {
            Some(info) => bluez::complete_metadata(info, source)?,
            None => bluez::create(source)?,
        };
        let defaults = bluez::parse(&info, id.address)?.context(VERIFY)?.device(id).settings.values;
        let changes = edits(creation, &defaults);
        let (expected, keys) = crate::split(crate::edited(&defaults, &changes, id, creation.target));
        let after = bluez::apply_settings(
            &info,
            id.address,
            &changes.iter().collect::<Vec<_>>(),
            &expected,
            Some(&keys),
        )?;
        let text = std::str::from_utf8(&after)?;
        let saved = bluez::parse(text, id.address)?.context(VERIFY)?;
        ensure!(matches(creation, source, &saved, true), VERIFY);
        Ok(match before {
            Some(info) => Edit {
                target: Target::Linux { from: id, to: id },
                before: Zeroizing::new(info.as_bytes().to_vec()),
                after,
            },
            None => Edit {
                target: Target::Directory { id },
                before: directory::snapshot(&self.site.root, id)?,
                after: directory::new_device(text),
            },
        })
    }

    pub(super) fn create_windows(
        &self,
        editor: &mut Editor<'_>,
        creation: &Creation,
        source: &Bond,
    ) -> Result<()> {
        let id = creation.id;
        ensure!(creation.target == Direction::ToWindows, STALE);
        can_import(source, id, &self.windows.inventory)?;
        self.windows.add(editor, id, source)?;
        let cache = self.windows.preview(id, source).settings;
        // Compare with what the addition wrote, including its own defaults.
        let mut current = self.windows.staged(editor, id)?;
        current.extend(cache.values.clone());
        let (keys, preferences): (Vec<_>, Vec<_>) =
            edits(creation, &current).into_iter().partition(|edit| edit.field.is_key());
        // A cache shared with another adapter keeps the names Windows has.
        if cache.unavailable.is_none() && !preferences.is_empty() {
            self.windows.preferences(editor, id, &preferences.iter().collect::<Vec<_>>())?;
        }
        if !keys.is_empty() {
            self.windows.keys(editor, id, &keys.iter().collect::<Vec<_>>())?;
        }
        Ok(())
    }
}
