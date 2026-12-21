//! Back up only the affected BlueZ records or small Windows fields. A backup
//! is never selected by a path supplied over the desktop connection.
use std::{
    fs::{self, DirBuilder, File},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{
    bluez::{device_path, read_info, trusted_dir},
    bond::Inventory,
    directory,
    store::{Edit, Target, UNDO_STALE, digest, persist},
};
use crate::{Device, Direction, History, Operation, Report, Selection};

#[derive(Serialize, Deserialize)]
struct Entry {
    target: Target,
    length: usize,
    original: [u8; 32],
    written: [u8; 32],
}

#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    pub selection: Selection,
    pub before: [u8; 32],
    pub after: [u8; 32],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    action_devices: Vec<Device>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    setting_devices: Vec<Device>,
    entries: Vec<Entry>,
}

impl Journal {
    pub fn history(&self, linux: &Inventory, windows: &Inventory) -> Option<History> {
        let devices = self
            .selection
            .links
            .iter()
            .map(|link| {
                // After an address move the Linux record is at the Windows address.
                let id = link.windows;
                let bond = linux
                    .entries
                    .get(&id)
                    .filter(|b| !b.name.is_empty())
                    .or_else(|| windows.entries.get(&id))?;
                Some((bond.device(id), self.selection.target(*link)))
            })
            .collect::<Option<_>>()?;
        let actions =
            self.action_devices.iter().cloned().zip(self.selection.actions.iter().copied()).collect();
        // Restoring an addition removes the entire new record or restores
        // the original cache, including all settings applied on creation.
        let settings = self
            .setting_devices
            .iter()
            .cloned()
            .zip(self.selection.settings.iter().cloned())
            .filter(|(_, e)| !self.selection.adding(e.id, e.target))
            .collect();
        let creations = self.selection.creations.iter().map(|c| (c.device(), c.target)).collect();
        Some(History { devices, actions, settings, creations })
    }
}

pub(super) struct Backup {
    pub dir: PathBuf,
    pub journal: Journal,
}

fn private(path: &Path) -> Result<()> {
    trusted_dir(path)?;
    ensure!(path.symlink_metadata()?.mode() & 0o077 == 0, "The backup folder must be private.");
    Ok(())
}

pub(super) struct VaultLock(File);

impl Drop for VaultLock {
    fn drop(&mut self) {
        // A concurrent fork can hold a duplicate until exec. Release our lock
        // here even if the underlying open file description outlives the job.
        let _ = self.0.unlock();
    }
}

pub(super) fn lock(vault: &Path) -> Result<VaultLock> {
    if !vault.try_exists()? {
        DirBuilder::new().mode(0o700).create(vault)?;
    }
    private(vault)?;
    let lock = File::open(vault)?;
    lock.try_lock().context("Another sync is running. Try again when it finishes.")?;
    Ok(VaultLock(lock))
}

impl Backup {
    pub fn create(
        vault: &Path,
        selection: Selection,
        report: &Report,
        edits: &[Edit],
        before: [u8; 32],
        after: [u8; 32],
    ) -> Result<Self> {
        let action_devices = selection
            .actions
            .iter()
            .map(|&action| report.action_device(action).cloned())
            .collect::<Result<Vec<_>>>()?;
        let setting_devices = selection
            .settings
            .iter()
            .map(|e| report.editable(&selection, e.id, e.target).cloned())
            .collect::<Result<Vec<_>>>()?;
        let timestamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let dir = vault.join(timestamp.to_string());
        DirBuilder::new().mode(0o700).create(&dir)?;
        let mut entries = Vec::new();
        for (index, edit) in edits.iter().enumerate() {
            persist(&dir, &format!("{index}.bin"), &edit.before)?;
            entries.push(Entry {
                target: edit.target,
                length: edit.before.len(),
                original: digest(&edit.before),
                written: digest(&edit.after),
            });
        }
        let journal = Journal { selection, before, after, action_devices, setting_devices, entries };
        persist(&dir, "backup.json", &serde_json::to_vec(&journal)?)?;
        File::open(vault)?.sync_all()?;
        Ok(Self { dir, journal })
    }

    pub fn mark_current(&self, vault: &Path) -> Result<()> {
        persist(vault, "latest", self.dir.file_name().context(UNDO_STALE)?.as_encoded_bytes())
    }

    pub fn latest(vault: &Path, hive: [u8; 32]) -> Result<Self> {
        private(vault)?;
        let id = fs::read_to_string(vault.join("latest"))?.parse::<u128>()?;
        let dir = vault.join(id.to_string());
        private(&dir)?;
        let journal: Journal = serde_json::from_slice(&fs::read(dir.join("backup.json"))?)?;
        ensure!(
            journal.after == hive
                && !journal.entries.is_empty()
                && journal.setting_devices.len() == journal.selection.settings.len()
                && journal
                    .setting_devices
                    .iter()
                    .zip(&journal.selection.settings)
                    .all(|(d, e)| d.id == e.id)
                && journal.action_devices.len() == journal.selection.actions.len()
                && journal
                    .action_devices
                    .iter()
                    .zip(&journal.selection.actions)
                    .all(|(device, action)| device.id == action.id),
            UNDO_STALE
        );
        Ok(Self { dir, journal })
    }

    pub fn restore(&self, root: &Path, hive: &[u8]) -> Result<Vec<Edit>> {
        ensure!(digest(hive) == self.journal.after, UNDO_STALE);
        let mut edits = Vec::new();
        for (index, saved) in self.journal.entries.iter().enumerate() {
            let original = Zeroizing::new(fs::read(self.dir.join(format!("{index}.bin")))?);
            ensure!(
                saved.length == original.len() && digest(&original) == saved.original,
                "The backup is incomplete."
            );
            let current = match saved.target {
                Target::Linux { from, to } => {
                    let selection = &self.journal.selection;
                    let completed = from == to
                        && (selection.adding(to, Direction::ToLinux)
                            || selection
                                .creations
                                .iter()
                                .any(|c| c.id == to && c.target == Direction::ToLinux));
                    ensure!(
                        from.adapter == to.adapter
                            && ((self.journal.selection.destination(from, Direction::ToLinux)? == to
                                && self
                                    .journal
                                    .selection
                                    .settings
                                    .iter()
                                    .any(|e| e.id == from && e.target == Direction::ToLinux))
                                || completed
                                || self.journal.selection.links.iter().any(|link| link.linux == from
                                    && link.windows == to
                                    && self.journal.selection.target(*link) == Direction::ToLinux)),
                        UNDO_STALE
                    );
                    ensure!(from == to || !device_path(root, from).try_exists()?, UNDO_STALE);
                    let info = read_info(root, to).context(UNDO_STALE)?;
                    Zeroizing::new(info.as_bytes().to_vec())
                }
                Target::Directory { id } => {
                    let selection = &self.journal.selection;
                    let created = selection
                        .creations
                        .iter()
                        .any(|c| c.target == Direction::ToLinux && c.id == id);
                    let action = selection
                        .actions
                        .iter()
                        .find(|a| a.target == Direction::ToLinux && a.id == id)
                        .map(|a| a.operation);
                    let live = directory::snapshot(root, id)?;
                    let added = created || action.context(UNDO_STALE)? == Operation::Add;
                    ensure!(original.is_empty() == added && live.is_empty() != added, UNDO_STALE);
                    directory::unpack(if added { &live } else { &original })?;
                    live
                }
                Target::Windows { offset } | Target::Registry { offset } => {
                    let valid = match saved.target {
                        Target::Registry { .. } => {
                            (self
                                .journal
                                .selection
                                .actions
                                .iter()
                                .any(|a| a.target == Direction::ToWindows)
                                || self
                                    .journal
                                    .selection
                                    .creations
                                    .iter()
                                    .any(|c| c.target == Direction::ToWindows)
                                || self
                                    .journal
                                    .selection
                                    .settings
                                    .iter()
                                    .any(|e| e.target == Direction::ToWindows))
                                && (1..=4096).contains(&saved.length)
                        }
                        _ => matches!(saved.length, 4 | 8 | 16),
                    };
                    ensure!(
                        self.journal.selection.writes(Direction::ToWindows) && valid && offset >= 4096,
                        UNDO_STALE
                    );
                    let value = hive
                        .get(offset..)
                        .and_then(|start| start.get(..saved.length))
                        .context(UNDO_STALE)?;
                    Zeroizing::new(value.to_vec())
                }
            };
            ensure!(digest(&current) == saved.written, UNDO_STALE);
            edits.push(Edit { target: saved.target.reversed(), before: current, after: original });
        }
        Ok(edits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duplicate_descriptor_does_not_extend_the_transaction() -> Result<()> {
        let root = tempfile::tempdir()?;
        let vault = root.path().join("vault");
        let previous = lock(&vault)?;
        let _inherited = previous.0.try_clone()?;
        assert!(lock(&vault).is_err());
        drop(previous);
        let _next = lock(&vault)?;
        Ok(())
    }
}
