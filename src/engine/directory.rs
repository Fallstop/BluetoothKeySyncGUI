//! A missing directory is the empty snapshot. A present directory has a
//! length-prefixed entry for each known BlueZ file, including empty files.
//! No path or filename ever comes from the journal or the desktop.
use std::{
    fs::{self, File},
    io::{ErrorKind, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use rustix::{
    fs::{CWD, OFlags, RenameFlags, renameat_with},
    process::geteuid,
};
use zeroize::Zeroizing;

use super::{
    bluez::{device_path, trusted_dir},
    store::{Bytes, STALE, persist},
};
use crate::Id;

const NAMES: [&str; 3] = ["info", "attributes", "ccc"];
const ABSENT: u32 = u32::MAX;
const LIMIT: usize = 1024 * 1024;
const UNSAFE: &str = "The Linux device folder has unexpected files or permissions. It was left alone.";

pub(super) fn available(root: &Path, id: Id) -> Result<()> {
    let dir = device_path(root, id);
    trusted_dir(root)?;
    trusted_dir(dir.parent().context(UNSAFE)?)?;
    ensure!(
        matches!(dir.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound),
        "Linux already has a folder at this address. Check Bluetooth settings first."
    );
    Ok(())
}

pub(super) fn new_device(info: &str) -> Bytes {
    let mut archive = Zeroizing::new(Vec::with_capacity(12 + info.len()));
    archive.extend_from_slice(&(info.len() as u32).to_le_bytes());
    archive.extend_from_slice(info.as_bytes());
    for _ in 1..NAMES.len() {
        archive.extend_from_slice(&ABSENT.to_le_bytes());
    }
    archive
}

fn read(dir: &Path) -> Result<Bytes> {
    trusted_dir(dir)?;
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        ensure!(NAMES.iter().any(|n| name == *n), UNSAFE);
    }
    let mut archive = Zeroizing::new(Vec::new());
    for name in NAMES {
        let input = File::options()
            .read(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(dir.join(name));
        let file = match input {
            Err(e) if name != "info" && e.kind() == ErrorKind::NotFound => {
                archive.extend_from_slice(&ABSENT.to_le_bytes());
                continue;
            }
            input => input.context(UNSAFE)?,
        };
        let meta = file.metadata()?;
        ensure!(
            meta.is_file()
                && meta.nlink() == 1
                && meta.uid() == geteuid().as_raw()
                && meta.mode() & 0o022 == 0
                && meta.len() <= LIMIT as u64,
            UNSAFE
        );
        archive.extend_from_slice(&(meta.len() as u32).to_le_bytes());
        let start = archive.len();
        file.take(LIMIT as u64 + 1).read_to_end(&mut archive)?;
        ensure!(archive.len() - start == meta.len() as usize, STALE);
    }
    Ok(archive)
}

pub(super) fn snapshot(root: &Path, id: Id) -> Result<Bytes> {
    let dir = device_path(root, id);
    trusted_dir(root)?;
    trusted_dir(dir.parent().context(UNSAFE)?)?;
    if matches!(dir.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound) {
        return Ok(Zeroizing::default());
    }
    read(&dir)
}

pub(super) fn unpack(mut archive: &[u8]) -> Result<[Option<&[u8]>; NAMES.len()]> {
    let mut files = [None; NAMES.len()];
    for entry in &mut files {
        let (length, rest) = archive.split_at_checked(4).context(UNSAFE)?;
        let size = u32::from_le_bytes(length.try_into()?);
        archive = rest;
        if size != ABSENT {
            ensure!(size as usize <= LIMIT, UNSAFE);
            let (bytes, rest) = archive.split_at_checked(size as usize).context(UNSAFE)?;
            *entry = Some(bytes);
            archive = rest;
        }
    }
    ensure!(files[0].is_some() && archive.is_empty(), UNSAFE);
    Ok(files)
}

/// Stage in the adapter directory so the final rename stays on one filesystem.
/// An unexpected device at the destination always wins.
pub(super) fn replace(root: &Path, id: Id, before: &[u8], after: &[u8]) -> Result<()> {
    let dir = device_path(root, id);
    let parent = dir.parent().context(UNSAFE)?;
    ensure!(before.is_empty() != after.is_empty(), UNSAFE);
    trusted_dir(root)?;
    trusted_dir(parent)?;
    let staging = tempfile::Builder::new()
        .prefix(".bks-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(parent)?;
    let staged = staging.path().join("device");
    if before.is_empty() {
        available(root, id)?;
        fs::DirBuilder::new().mode(0o700).create(&staged)?;
        for (name, data) in NAMES.iter().zip(unpack(after)?) {
            if let Some(bytes) = data {
                persist(&staged, name, bytes)?;
            }
        }
        ensure!(*read(&staged)? == *after, STALE);
        renameat_with(CWD, &staged, CWD, &dir, RenameFlags::NOREPLACE)?;
    } else {
        ensure!(*snapshot(root, id)? == *before, STALE);
        renameat_with(CWD, &dir, CWD, &staged, RenameFlags::NOREPLACE)?;
        if !read(&staged).is_ok_and(|data| *data == before) {
            // An unexpected writer changed the directory during the rename.
            // Preserve it even if the original name has already been reused.
            let saved = staging.keep();
            renameat_with(CWD, &staged, CWD, &dir, RenameFlags::NOREPLACE)
                .with_context(|| format!("Keep the original pairing at {}.", saved.display()))?;
            fs::remove_dir(saved)?;
            anyhow::bail!(STALE);
        }
    }
    staging.close()?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
