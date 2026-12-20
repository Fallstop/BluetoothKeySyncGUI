use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::FileExt,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

use super::bluez::{device_path, read_info};
use super::directory;
use crate::Id;

pub(super) const STALE: &str = "Pairings changed after comparison. Compare again before syncing.";
pub(super) const UNDO_STALE: &str = "A pairing has changed since this backup. Nothing was restored.";
pub(super) type Bytes = Zeroizing<Vec<u8>>;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) enum Target {
    Linux { from: Id, to: Id },
    Directory { id: Id },
    Windows { offset: usize },
    Registry { offset: usize },
}

impl Target {
    pub fn reversed(self) -> Self {
        match self {
            Self::Linux { from, to } => Self::Linux { from: to, to: from },
            Self::Windows { .. } | Self::Registry { .. } | Self::Directory { .. } => self,
        }
    }
}

pub(super) struct Edit {
    pub target: Target,
    pub before: Bytes,
    pub after: Bytes,
}

fn length(file: &File) -> Result<usize> {
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && (8192..=512 * 1024 * 1024).contains(&metadata.len()),
        "Select the Windows SYSTEM file from the System32/config folder."
    );
    Ok(metadata.len() as usize)
}

pub(crate) fn check_header(file: &File) -> Result<()> {
    let len = length(file)?;
    let mut page = [0; 4096];
    file.read_exact_at(&mut page, 0)?;
    ensure!(
        super::regf::header_length(&page)? <= len - page.len(),
        "The Windows registry file is incomplete."
    );
    Ok(())
}

pub(super) fn hive_bytes(file: &File) -> Result<Bytes> {
    let mut bytes = Zeroizing::new(vec![0; length(file)?]);
    file.read_exact_at(&mut bytes, 0)?;
    ensure!(length(file)? == bytes.len(), STALE);
    Ok(bytes)
}

pub(super) fn digest(data: &[u8]) -> [u8; 32] {
    *blake3::hash(data).as_bytes()
}

pub(super) fn persist(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(name))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub(super) fn check_move(root: &Path, from: Id, to: Id) -> Result<()> {
    if from == to {
        return Ok(());
    }
    ensure!(from.adapter == to.adapter, "Bluetooth adapters differ.");
    let dest = device_path(root, to);
    let cache = root.join(to.adapter.to_string()).join("cache").join(to.address.to_string());
    for path in [dest, cache] {
        match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => bail!("Linux already has a record at this address. Leave this device unchecked."),
        }
    }
    Ok(())
}

fn move_dir(root: &Path, from: Id, to: Id) -> Result<()> {
    if from == to {
        return Ok(());
    }
    let source = device_path(root, from);
    let dest = device_path(root, to);
    renameat_with(CWD, &source, CWD, &dest, RenameFlags::NOREPLACE)?;
    File::open(source.parent().context(STALE)?)?.sync_all()?;
    Ok(())
}

fn unchanged(root: &Path, file: &File, edit: &Edit) -> Result<()> {
    match edit.target {
        Target::Linux { from, .. } => ensure!(read_info(root, from)?.as_bytes() == *edit.before, STALE),
        Target::Directory { id } => ensure!(directory::snapshot(root, id)? == edit.before, STALE),
        Target::Windows { offset } | Target::Registry { offset } => {
            let mut check = Zeroizing::new(vec![0; edit.before.len()]);
            file.read_exact_at(&mut check, offset as u64)?;
            ensure!(check == edit.before, STALE);
        }
    }
    Ok(())
}

fn apply(root: &Path, file: &File, edit: &Edit) -> Result<()> {
    match edit.target {
        Target::Linux { from, to } => {
            let dir = device_path(root, from);
            persist(&dir, "info", &edit.after)?;
            move_dir(root, from, to)?;
            ensure!(read_info(root, to)?.as_bytes() == *edit.after, "Linux verification failed.");
        }
        Target::Directory { id } => directory::replace(root, id, &edit.before, &edit.after)?,
        Target::Windows { offset } | Target::Registry { offset } => {
            file.write_all_at(&edit.after, offset as u64)?;
        }
    }
    Ok(())
}

fn roll_back(root: &Path, file: &File, edit: &Edit) -> Result<()> {
    match edit.target {
        Target::Linux { from, to } => {
            let current = if device_path(root, from).try_exists()? { from } else { to };
            let bytes = read_info(root, current)?;
            if bytes.as_bytes() != *edit.before {
                ensure!(bytes.as_bytes() == *edit.after, STALE);
                persist(&device_path(root, current), "info", &edit.before)?;
            }
            move_dir(root, current, from)?;
            ensure!(read_info(root, from)?.as_bytes() == *edit.before, STALE);
        }
        Target::Directory { id } => {
            let current = directory::snapshot(root, id)?;
            if current != edit.before {
                ensure!(current == edit.after, STALE);
                directory::replace(root, id, &edit.after, &edit.before)?;
                ensure!(directory::snapshot(root, id)? == edit.before, STALE);
            }
        }
        Target::Windows { offset } | Target::Registry { offset } => {
            let mut check = Zeroizing::new(vec![0; edit.before.len()]);
            file.read_exact_at(&mut check, offset as u64)?;
            // A short write can leave a prefix of the new field.
            let prefix = check.iter().zip(edit.after.iter()).take_while(|(a, b)| a == b).count();
            ensure!(check[prefix..] == edit.before[prefix..], STALE);
            if check != edit.before {
                file.write_all_at(&edit.before, offset as u64)?;
            }
        }
    }
    Ok(())
}

pub(super) fn commit(
    root: &Path,
    file: &File,
    edits: &[Edit],
    before: [u8; 32],
    after: [u8; 32],
    backup: &Path,
) -> Result<()> {
    let mut started = 0;
    let verify = |expected| -> Result<()> {
        if before != after {
            file.sync_all()?;
        }
        ensure!(digest(&hive_bytes(file)?) == expected, "Windows verification failed.");
        Ok(())
    };
    let result: Result<()> = (|| {
        for edit in edits {
            // Never include a concurrent writer's edit in our rollback.
            unchanged(root, file, edit)?;
            started += 1;
            apply(root, file, edit)?;
        }
        verify(after)?;
        for edit in edits {
            match edit.target {
                Target::Linux { to, .. } => {
                    ensure!(read_info(root, to)?.as_bytes() == *edit.after, STALE)
                }
                Target::Directory { id } => {
                    ensure!(directory::snapshot(root, id)? == edit.after, STALE)
                }
                _ => {}
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        if started == 0 {
            return Err(error);
        }
        let mut complete = true;
        for edit in edits[..started].iter().rev() {
            complete &= roll_back(root, file, edit).is_ok();
        }
        if !complete || verify(before).is_err() {
            bail!(
                "Verification failed. Recovery may be incomplete. Keep the backup at {}.",
                backup.display()
            );
        }
        bail!("Changes rolled back. {error}");
    }
    Ok(())
}
