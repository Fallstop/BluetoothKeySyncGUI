//! The worker owns this module. The desktop sees only the report and receipt.
mod backup;
mod bluez;
mod bond;
mod create;
mod directory;
#[cfg(test)]
pub(crate) mod fixtures;
mod manage;
mod regf;
mod service;
mod store;
pub(crate) use store::check_header;
mod windows;

use anyhow::{Context, Result, ensure};
use rustix::fs::{OFlags, fcntl_getfl};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::PathBuf,
};
use zeroize::Zeroizing;

use crate::{Direction, Id, Pair, Receipt, Report, Selection};
use backup::Backup;
use bond::Inventory;
use service::Controller;
use store::{Edit, STALE, Target, UNDO_STALE, digest, hive_bytes};
use windows::Windows;

const READ_ONLY: &str = "Windows is read-only. Restart into Linux and enable Windows changes. Copies and read-only mounts stay locked.";
const VERIFY: &str = "The new pairing could not be verified. No changes were made.";

pub(crate) fn check_windows(file: &File) -> Result<crate::discovery::Counts> {
    let windows = Windows::parse(&hive_bytes(file)?)?;
    let mut counts = crate::discovery::Counts::default();
    for bond in windows.inventory.entries.values() {
        match (bond.classic.is_some(), bond.le.is_some(), bond.issue) {
            (true, false, None) => counts.classic += 1,
            (false, true, None) => counts.low_energy += 1,
            (true, true, None) => counts.dual += 1,
            _ => counts.incomplete += 1,
        }
    }
    Ok(counts)
}

struct Site {
    file: File,
    root: PathBuf,
    vault: PathBuf,
    control: Controller,
}

pub(crate) struct Engine {
    site: Site,
    windows: Windows,
    revision: [u8; 32],
    linux: Inventory,
    latest: Option<Backup>,
    pub report: Report,
}

impl Engine {
    pub fn local(file: File) -> Result<Self> {
        Self::open(Site {
            file,
            root: "/var/lib/bluetooth".into(),
            vault: "/var/lib/bluetooth-key-sync".into(),
            control: Controller::detect(),
        })
    }

    fn open(site: Site) -> Result<Self> {
        let bytes = hive_bytes(&site.file)?;
        let windows = Windows::parse(&bytes)?;
        let revision = digest(&bytes);
        let linux = bluez::inventory(&site.root)?;
        let mut report = bond::report(&windows.inventory, &linux);
        manage::annotate(&mut report, &windows, &linux, &site.root);
        for (side, inventory) in
            [(Direction::ToWindows, &windows.inventory), (Direction::ToLinux, &linux)]
        {
            report.adapters.extend(inventory.adapters.iter().map(|adapter| (side, *adapter)));
        }
        if !writable(&site.file)? {
            report.read_only = Some(READ_ONLY.into());
        }
        let latest = Backup::latest(&site.vault, revision).ok().filter(|previous| {
            (!previous.journal.selection.writes(Direction::ToWindows) || report.read_only.is_none())
                && previous.restore(&site.root, &bytes).is_ok()
        });
        report.undo =
            latest.as_ref().and_then(|b| b.journal.history(&linux, &windows.inventory)).map(Box::new);
        Ok(Self { site, windows, revision, linux, latest, report })
    }

    fn current_info(&self, id: Id) -> Result<Zeroizing<String>> {
        let info = bluez::read_info(&self.site.root, id).context(STALE)?;
        let current = bluez::parse(&info, id.address)?.context(STALE)?;
        ensure!(Some(&current) == self.linux.entries.get(&id), STALE);
        Ok(info)
    }

    fn prepare_linux(&self, pairs: &[&Pair]) -> Result<Vec<Edit>> {
        let mut edits = Vec::new();
        for pair in pairs {
            let from = pair.linux.id;
            let to = pair.windows.id;
            store::check_move(&self.site.root, from, to)?;
            let info = self.current_info(from)?;
            let source = self.windows.inventory.entries.get(&to).context(STALE)?;
            let after = bluez::updated(&info, source, &pair.changes)?;
            let updated = bluez::parse(&after, to.address)?.context(VERIFY)?;
            let check = bond::compare(source, &updated, to, to);
            ensure!(check.blocked.is_none() && check.changes.is_empty(), VERIFY);
            edits.push(Edit {
                target: Target::Linux { from, to },
                before: Zeroizing::new(info.as_bytes().to_vec()),
                after: Zeroizing::new(after.as_bytes().to_vec()),
            });
        }
        Ok(edits)
    }

    // Coalesce a settings change and a pairing sync into one reversible file
    // replacement. The original ID still identifies a device moving address.
    fn prepare_settings(&self, plan: &Selection, edits: &mut Vec<Edit>) -> Result<()> {
        let ids: BTreeSet<_> =
            plan.settings.iter().filter(|e| e.target == Direction::ToLinux).map(|e| e.id).collect();
        for id in ids {
            let target = Direction::ToLinux;
            let changes: Vec<_> =
                plan.settings.iter().filter(|e| e.target == target && e.id == id).collect();
            let device = self.report.editable(plan, id, target)?;
            let (expected, keys) = crate::split(device.settings.edited(&plan.settings, id, target));
            // Review keeps key edits off a record that is also synced or added.
            let keys = changes.iter().any(|e| e.field.is_key()).then_some(&keys);
            if plan.adding(id, target) {
                ensure!(keys.is_none(), STALE);
                let edit = edits
                    .iter_mut()
                    .find(|e| match e.target {
                        Target::Linux { from, .. } => from == id,
                        Target::Directory { id: new } => new == id,
                        _ => false,
                    })
                    .context(STALE)?;
                let directory = matches!(edit.target, Target::Directory { .. });
                let info = if directory {
                    directory::unpack(&edit.after)?[0].context(STALE)?
                } else {
                    edit.after.as_slice()
                };
                let text = std::str::from_utf8(info)?;
                let updated = bluez::apply_settings(text, id.address, &changes, &expected, None)?;
                edit.after = if directory {
                    directory::new_device(std::str::from_utf8(&updated)?)
                } else {
                    updated
                };
                continue;
            }
            let original = self.current_info(id)?;
            ensure!(self.linux.revisions.get(&id) == Some(&digest(original.as_bytes())), STALE);
            if let Some(edit) =
                edits.iter_mut().find(|e| matches!(e.target,Target::Linux{from,..} if from == id))
            {
                ensure!(edit.before.as_slice() == original.as_bytes() && keys.is_none(), STALE);
                let Target::Linux { to, .. } = edit.target else { unreachable!() };
                edit.after = bluez::apply_settings(
                    std::str::from_utf8(&edit.after)?,
                    to.address,
                    &changes,
                    &expected,
                    None,
                )?;
            } else {
                let to = plan.destination(id, target)?;
                store::check_move(&self.site.root, id, to)?;
                let after = bluez::apply_settings(&original, to.address, &changes, &expected, keys)?;
                edits.push(Edit {
                    target: Target::Linux { from: id, to },
                    before: Zeroizing::new(original.as_bytes().to_vec()),
                    after,
                });
            }
        }
        Ok(())
    }

    fn prepare_windows(&self, pairs: &[&Pair], bytes: &mut [u8]) -> Result<Vec<Edit>> {
        let mut patches = Vec::new();
        let mut selected = BTreeSet::new();
        for pair in pairs {
            let id = pair.linux.id;
            self.current_info(id)?;
            selected.insert(id);
            patches.extend(self.windows.patches(pair, &self.linux.entries[&id])?);
        }
        patches.sort_by_key(|p| p.offset);
        let mut end = 4096;
        let mut edits = Vec::new();
        for patch in patches {
            ensure!(patch.offset >= end, VERIFY);
            end = patch.offset.checked_add(patch.data.len()).context(VERIFY)?;
            let slot = bytes.get_mut(patch.offset..end).context(VERIFY)?;
            if slot == *patch.data {
                continue;
            }
            edits.push(Edit {
                target: Target::Windows { offset: patch.offset },
                before: Zeroizing::new(slot.to_vec()),
                after: patch.data,
            });
            slot.copy_from_slice(&edits.last().context(VERIFY)?.after);
        }
        let staged = Windows::parse(bytes)?.inventory.entries;
        ensure!(staged.len() == self.windows.inventory.entries.len() && !edits.is_empty(), VERIFY);
        for (id, value) in staged {
            if selected.contains(&id) {
                let check = bond::compare(&value, &self.linux.entries[&id], id, id);
                ensure!(check.blocked.is_none() && check.changes.is_empty(), VERIFY);
            } else {
                ensure!(self.windows.inventory.entries.get(&id) == Some(&value), VERIFY);
            }
        }
        Ok(edits)
    }

    fn transaction(
        &self,
        selection: &Selection,
        job: impl FnOnce() -> Result<Receipt>,
    ) -> Result<Receipt> {
        let _lock = backup::lock(&self.site.vault)?;
        if selection.writes(Direction::ToWindows) {
            ensure!(self.report.read_only.is_none() && writable(&self.site.file)?, READ_ONLY);
            self.site.file.try_lock().context("The Windows registry is busy. Try again.")?;
        } else {
            self.site.file.try_lock_shared().context("The Windows registry is busy. Try again.")?;
        }
        let result = (|| {
            let guard = self.site.control.pause(selection.writes(Direction::ToLinux))?;
            let result = job();
            let restart = guard.resume();
            match (result, restart) {
                (Ok(mut receipt), Some(message)) => {
                    receipt.warning = Some(match receipt.warning.take() {
                        Some(first) => format!("{first} {message}"),
                        None => message,
                    });
                    Ok(receipt)
                }
                (Err(error), Some(message)) => anyhow::bail!("{error} {message}"),
                (result, _) => result,
            }
        })();
        let _ = self.site.file.unlock();
        result
    }

    pub fn sync(&mut self, selection: Selection) -> Result<Receipt> {
        let pairs = self.report.review(&selection)?;
        let created = self.created(&selection.creations)?;
        self.check_imports(&selection, &created)?;
        let (linux, windows): (Vec<_>, Vec<_>) =
            pairs.into_iter().partition(|pair| selection.target(pair.link()) == Direction::ToLinux);
        self.transaction(&selection, || {
            let mut bytes = hive_bytes(&self.site.file)?;
            ensure!(digest(&bytes) == self.revision && self.site.file.metadata()?.nlink() != 0, STALE);
            // Prepare both halves against the original snapshot. A review may
            // use a different source for each device, never the same one twice.
            let mut edits = self.prepare_linux(&linux)?;
            for action in &selection.actions {
                if action.target == Direction::ToLinux {
                    edits.push(self.directory_edit(*action)?);
                }
            }
            for (creation, source) in selection.creations.iter().zip(&created) {
                if creation.target == Direction::ToLinux {
                    edits.push(self.create_linux(creation, source)?);
                }
            }
            self.prepare_settings(&selection, &mut edits)?;
            edits.extend(self.registry_edits(&windows, &selection, &created, &mut bytes)?);
            let after = digest(&bytes);
            drop(bytes);
            let backup = Backup::create(
                &self.site.vault,
                selection.clone(),
                &self.report,
                &edits,
                self.revision,
                after,
            )
            .context("Could not save a private backup. No pairings were changed.")?;
            if selection.writes(Direction::ToLinux) {
                self.site.control.verify_paused()?;
            }
            store::commit(&self.site.root, &self.site.file, &edits, self.revision, after, &backup.dir)?;
            let warning = backup
                .mark_current(&self.site.vault)
                .err()
                .map(|_| "The backup was saved but automatic undo is unavailable.".to_string());
            Ok(Receipt { backup: backup.dir.display().to_string(), warning })
        })
    }

    pub fn undo(&self) -> Result<Receipt> {
        let saved = self.latest.as_ref().context(UNDO_STALE)?;
        let journal = &saved.journal;
        self.transaction(&journal.selection, || {
            let current = Backup::latest(&self.site.vault, self.revision).context(UNDO_STALE)?;
            ensure!(current.dir == saved.dir, UNDO_STALE);
            let mut bytes = hive_bytes(&self.site.file)?;
            let edits = saved.restore(&self.site.root, &bytes)?;
            for edit in &edits {
                if let Target::Windows { offset } | Target::Registry { offset } = edit.target {
                    bytes[offset..offset + edit.after.len()].copy_from_slice(&edit.after);
                }
            }
            ensure!(digest(&bytes) == journal.before, UNDO_STALE);
            drop(bytes);
            if journal.selection.writes(Direction::ToLinux) {
                self.site.control.verify_paused()?;
            }
            store::commit(
                &self.site.root,
                &self.site.file,
                &edits,
                journal.after,
                journal.before,
                &saved.dir,
            )?;
            let _ = fs::remove_file(self.site.vault.join("latest"));
            Ok(Receipt { backup: saved.dir.display().to_string(), warning: None })
        })
    }

    pub fn refresh(self) -> Result<Self> {
        Self::open(self.site)
    }
}

fn writable(file: &File) -> Result<bool> {
    let flags = fcntl_getfl(file)?;
    Ok(flags.contains(OFlags::RDWR) && !flags.contains(OFlags::APPEND) && file.metadata()?.nlink() == 1)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod compatibility_tests;

#[cfg(test)]
mod manage_tests;

#[cfg(test)]
mod key_tests;
