//! Creation and removal are explicit, independently reviewed operations.
//! The desktop supplies only an id and a destination. All data is selected
//! again from the worker's inventories while the stores are locked.
use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;

use super::{
    Engine, STALE, VERIFY, Windows, bluez,
    bond::{self, Bond, Inventory},
    directory,
    regf::Editor,
    store::{Edit, Target, digest, hive_bytes},
};
use crate::{DeviceAction, Direction, Id, Operation, Pair, Report, Selection};

pub(super) fn can_import(source: &Bond, id: Id, other: &Inventory) -> Result<()> {
    ensure!(source.issue.is_none() && !other.entries.contains_key(&id), STALE);
    ensure!(id.adapter != id.address, "The device and adapter addresses must differ.");
    ensure!(
        other.adapters.contains(&id.adapter),
        "The same Bluetooth adapter is missing on the other system."
    );
    ensure!(
        source.le.is_some() || source.identity.is_none(),
        "The saved Low Energy identity has no matching pairing."
    );
    if source.le.is_some() {
        let random = source.random.context("The saved Low Energy address type is missing.")?;
        ensure!(!random || id.address.is_static(), "This Low Energy address is temporary.");
        ensure!(
            !other
                .entries
                .iter()
                .any(|(peer, record)| peer.adapter == id.adapter && source.shares_identity(record)),
            "The same Bluetooth identity is already saved at another address. Check the match."
        );
    }
    Ok(())
}

pub(super) fn annotate(
    report: &mut Report,
    windows: &Windows,
    linux: &Inventory,
    root: &std::path::Path,
) {
    for device in &mut report.windows_only {
        let id = device.id;
        let source = &windows.inventory.entries[&id];
        let preview = can_import(source, id, linux).and_then(|()| {
            if linux.revisions.contains_key(&id) {
                let info = bluez::read_info(root, id)?;
                let complete = bluez::complete_metadata(&info, source)?;
                Ok(bluez::parse(&complete, id.address)?.context(VERIFY)?.device(id))
            } else {
                directory::available(root, id)?;
                bluez::preview(source, id)
            }
        });
        match preview {
            Ok(mut destination) => {
                for field in crate::Setting::LOCATION {
                    destination.settings.values.remove(&field);
                }
                report.additions.push((Direction::ToLinux, destination))
            }
            Err(e) => device.import_issue = Some(e.to_string()),
        }
    }
    for device in &mut report.linux_only {
        let id = device.id;
        let source = &linux.entries[&id];
        device.import_issue = can_import(source, id, &windows.inventory)
            .and_then(|()| windows.accepts(id, source))
            .err()
            .map(|e| e.to_string());
        if device.import_issue.is_none() {
            report.additions.push((Direction::ToWindows, windows.preview(id, source)));
        }
    }
}

fn verify(source: &Bond, dest: &Bond, id: Id, target: Direction) -> Result<()> {
    let pair = match target {
        Direction::ToLinux => bond::compare(source, dest, id, id),
        Direction::ToWindows => bond::compare(dest, source, id, id),
    };
    ensure!(pair.blocked.is_none() && pair.changes.is_empty() && !pair.partial, VERIFY);
    Ok(())
}

impl Engine {
    /// Each add is compared with the original destination inventory. Check
    /// the other pending additions too, before building any temporary edits.
    pub(super) fn check_imports(&self, plan: &Selection, created: &[Bond]) -> Result<()> {
        let mut pending = Vec::new();
        for action in plan.actions.iter().filter(|a| a.operation == Operation::Add) {
            let inventory = match action.target {
                Direction::ToLinux => &self.windows.inventory,
                Direction::ToWindows => &self.linux,
            };
            pending.push((action.target, action.id, inventory.entries.get(&action.id).context(STALE)?));
        }
        for (creation, bond) in plan.creations.iter().zip(created) {
            let existing = match creation.target {
                Direction::ToLinux => &self.linux,
                Direction::ToWindows => &self.windows.inventory,
            };
            // Refuse a doomed request before the Bluetooth service is paused.
            can_import(bond, creation.id, existing)?;
            pending.push((creation.target, creation.id, bond));
        }
        let mut imports: Vec<(Direction, Id, &Bond)> = Vec::new();
        for (target, id, source) in pending {
            if source.identity.is_some() {
                ensure!(
                    !imports.iter().any(|(other, peer, previous)| {
                        *other == target
                            && peer.adapter == id.adapter
                            && source.shares_identity(previous)
                    }),
                    "Two additions share a Bluetooth identity. Choose just one address for this device."
                );
                imports.push((target, id, source));
            }
        }
        Ok(())
    }

    pub(super) fn directory_edit(&self, action: DeviceAction) -> Result<Edit> {
        let id = action.id;
        if action.operation == Operation::Add
            && let Some(revision) = self.linux.revisions.get(&id)
        {
            let source = self.windows.inventory.entries.get(&id).context(STALE)?;
            can_import(source, id, &self.linux)?;
            let before = bluez::read_info(&self.site.root, id)?;
            ensure!(digest(before.as_bytes()) == *revision, STALE);
            let after = bluez::complete_metadata(&before, source)?;
            let generated = bluez::parse(&after, id.address)?.context(VERIFY)?;
            verify(source, &generated, id, Direction::ToLinux)?;
            return Ok(Edit {
                target: Target::Linux { from: id, to: id },
                before: Zeroizing::new(before.as_bytes().to_vec()),
                after: Zeroizing::new(after.as_bytes().to_vec()),
            });
        }
        let before = directory::snapshot(&self.site.root, id)?;
        let after = match action.operation {
            Operation::Add => {
                directory::available(&self.site.root, id)?;
                let source = self.windows.inventory.entries.get(&id).context(STALE)?;
                can_import(source, id, &self.linux)?;
                let info = bluez::create(source)?;
                let generated = bluez::parse(&info, id.address)?.context(VERIFY)?;
                verify(source, &generated, id, Direction::ToLinux)?;
                directory::new_device(&info)
            }
            Operation::Remove => {
                let info = directory::unpack(&before)?[0].context(STALE)?;
                ensure!(self.linux.revisions.get(&id) == Some(&digest(info)), STALE);
                Zeroizing::default()
            }
        };
        Ok(Edit { target: Target::Directory { id }, before, after })
    }

    pub(super) fn registry_edits(
        &self,
        pairs: &[&Pair],
        plan: &Selection,
        created: &[Bond],
        bytes: &mut [u8],
    ) -> Result<Vec<Edit>> {
        let mut edits = if pairs.is_empty() { vec![] } else { self.prepare_windows(pairs, bytes)? };
        let selected: Vec<_> =
            plan.actions.iter().filter(|a| a.target == Direction::ToWindows).collect();
        let mut settings = std::collections::BTreeMap::new();
        for change in plan.settings.iter().filter(|e| e.target == Direction::ToWindows) {
            settings.entry(change.id).or_insert_with(Vec::new).push(change);
        }
        let creations: Vec<_> = plan
            .creations
            .iter()
            .zip(created)
            .filter(|(creation, _)| creation.target == Direction::ToWindows)
            .collect();
        if selected.is_empty() && settings.is_empty() && creations.is_empty() {
            return Ok(edits);
        }
        // Edits to a controller can share a page with updates. Produce a
        // single non-overlapping diff for the final staged image instead.
        edits.clear();
        let mut editor = Editor::new(bytes)?;
        for action in &selected {
            let id = action.id;
            match action.operation {
                Operation::Add => {
                    self.current_info(id)?;
                    let source = self.linux.entries.get(&id).context(STALE)?;
                    can_import(source, id, &self.windows.inventory)?;
                    self.windows.add(&mut editor, id, source)?;
                }
                Operation::Remove => self.windows.remove(&mut editor, id)?,
            }
        }
        for (creation, source) in &creations {
            self.create_windows(&mut editor, creation, source)?;
        }
        for (&id, changes) in &settings {
            let (keys, preferences): (Vec<_>, Vec<_>) = changes
                .iter()
                .copied()
                .filter(|e| !crate::Setting::LOCATION.contains(&e.field))
                .partition(|e| e.field.is_key());
            if !preferences.is_empty() {
                self.windows.preferences(&mut editor, id, &preferences)?;
            }
            if !keys.is_empty() {
                self.windows.keys(&mut editor, id, &keys)?;
            }
            let to = plan.destination(id, Direction::ToWindows)?;
            let kind = changes
                .iter()
                .find(|e| e.field == crate::Setting::AddressType)
                .map(|e| e.value.as_deref() == Some("static"));
            if to != id || kind.is_some() {
                self.windows.correct_address(&mut editor, id, to, kind)?;
            }
        }
        drop(editor);

        let mut results = Windows::parse(bytes)?.inventory.entries;
        for action in &selected {
            let id = action.id;
            match action.operation {
                Operation::Add => {
                    let dest = results.remove(&id).context(VERIFY)?;
                    verify(&self.linux.entries[&id], &dest, id, Direction::ToWindows)?;
                    if settings.contains_key(&id) {
                        let target = Direction::ToWindows;
                        let defaults = &self.report.editable(plan, id, target)?.settings;
                        ensure!(
                            dest.settings.values
                                == defaults.edited_preferences(&plan.settings, id, target)
                                && dest.settings.unavailable.is_none(),
                            VERIFY
                        );
                    }
                }
                Operation::Remove => ensure!(!results.contains_key(&id), VERIFY),
            }
        }
        for (creation, source) in &creations {
            let saved = results.remove(&creation.id).context(VERIFY)?;
            let cached = saved.settings.unavailable.is_none();
            ensure!(super::create::matches(creation, source, &saved, cached), VERIFY);
        }
        for (id, previous) in &self.windows.inventory.entries {
            if selected.iter().any(|a| a.id == *id && a.operation == Operation::Remove) {
                continue;
            }
            let target = Direction::ToWindows;
            let to = plan.destination(*id, target)?;
            let current = results.remove(&to).context(VERIFY)?;
            let changed = settings.contains_key(id);
            let keyed = changed && settings[id].iter().any(|e| e.field.is_key());
            if changed {
                let expected = previous.settings.edited_preferences(&plan.settings, *id, target);
                let keys = crate::split(crate::edited(&previous.keys, &plan.settings, *id, target)).1;
                let kind = settings[id]
                    .iter()
                    .find(|e| e.field == crate::Setting::AddressType)
                    .map(|e| e.value.as_deref() == Some("static"))
                    .or(previous.random);
                // Keys can be edited where the shared display cache cannot.
                let cache = settings[id].iter().any(|e| !e.field.is_key());
                ensure!(
                    current.settings.values == expected
                        && current.settings.unavailable
                            == previous.settings.unavailable.clone().filter(|_| !cache)
                        && current.keys == keys
                        && current.random == kind,
                    VERIFY
                );
            }
            if pairs.iter().any(|pair| pair.windows.id == *id) {
                let check = bond::compare(&current, &self.linux.entries[id], *id, *id);
                ensure!(check.blocked.is_none() && check.changes.is_empty(), VERIFY);
            } else if changed {
                ensure!(
                    current.issue == previous.issue
                        && (keyed
                            || (current.le == previous.le
                                && current.classic == previous.classic
                                && current.identity == previous.identity)),
                    VERIFY
                );
            } else {
                ensure!(&current == previous, VERIFY);
            }
        }
        ensure!(results.is_empty(), VERIFY);
        let original = hive_bytes(&self.site.file)?;
        ensure!(original.len() == bytes.len() && digest(&original) == self.revision, STALE);
        ensure!(original[..4096] == bytes[..4096], VERIFY);
        for (index, (old, new)) in original.chunks(4096).zip(bytes.chunks(4096)).enumerate().skip(1) {
            if old == new {
                continue;
            }
            // Keep unrelated registry data out of the backup. Coalesce nearby
            // changes within a cell, never across a page boundary.
            let mut pos = 0;
            while let Some(first) = (pos..old.len()).find(|&i| old[i] != new[i]) {
                let mut end = first + 1;
                pos = end;
                while pos < old.len() && pos - end < 16 {
                    if old[pos] != new[pos] {
                        end = pos + 1;
                    }
                    pos += 1;
                }
                edits.push(Edit {
                    target: Target::Registry { offset: 4096 * index + first },
                    before: Zeroizing::new(old[first..end].to_vec()),
                    after: Zeroizing::new(new[first..end].to_vec()),
                });
            }
        }
        ensure!(!edits.is_empty() && edits.len() <= 8192, VERIFY);
        Ok(edits)
    }
}
