//! The authorized worker can mount exactly one re-identified Windows volume.
//! No caller-supplied path, mount option, or executable crosses this boundary.
mod udisks;

use std::{
    fs::File,
    io::Read,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use rustix::fs::{AtFlags, Dir, Mode, OFlags, ResolveFlags, StatxFlags, openat2, statx};
use zeroize::Zeroizing;

use super::{Block, CHANGED, VolumeRequest, blocks, disk_sequence, is_ntfs};
pub use udisks::udisks_available;
use udisks::{Drive, Mapping, Mount};

impl VolumeRequest {
    fn matches(&self, device: &Block) -> bool {
        let kind = device.fstype.as_deref().unwrap_or_default().to_ascii_lowercase();
        device.size > 4_000_000_000
            && device.size == self.size
            && device.uuid == self.uuid
            && device.mountpoints.iter().all(Option::is_none)
            && if self.encrypted { kind == "bitlocker" } else { is_ntfs(&kind) }
    }

    fn resolve(&self) -> Result<Block> {
        blocks()?
            .into_iter()
            .find(|b| {
                self.matches(b)
                    && b.path.starts_with("/dev")
                    && b.path.metadata().is_ok_and(|meta| {
                        meta.file_type().is_block_device() && meta.rdev() == self.number
                    })
            })
            .context(CHANGED)
    }
}

// Fields drop in declaration order. The mount must go away before its
// backing mapping can be locked. The engine drops its file before either.
pub(crate) struct Lease {
    _mount: Mount,
    _mapping: Option<Mapping>,
}

pub(crate) fn open_volume(
    request: VolumeRequest,
    ask: impl FnMut(bool) -> Result<Zeroizing<String>>,
) -> Result<(File, Lease)> {
    // Test support for openat2 and mount IDs before changing device state.
    let supported =
        "This kernel cannot verify mounts. Open the drive in your file manager, then refresh.";
    mount_id(&open_root(Path::new("/proc")).context(supported)?).context(supported)?;
    let selected = request.resolve()?;
    let drive = Drive::connect(&selected.path, &request)?;
    let (drive, mapping) = if request.encrypted {
        let (clear, mapping) = drive.unlock(request.write, ask)?;
        (clear, Some(mapping))
    } else {
        (drive, None)
    };
    let (file, mount) = with_mount(request.write, |write| drive.mount(write))?;
    Ok((file, Lease { _mount: mount, _mapping: mapping }))
}

fn with_mount(write: bool, mut mount: impl FnMut(bool) -> Result<Mount>) -> Result<(File, Mount)> {
    let initial = mount(false)?;
    let (file, offline) = inspect(&initial.dir, false)?;
    if !write || !offline {
        return Ok((file, initial));
    }
    drop(file);
    drop(initial);
    // A dirty filesystem can refuse writable mounting even after a clean
    // Windows shutdown. Recheck the new mount before allowing any writes.
    if let Ok(writable) = mount(true) {
        let (file, safe) = inspect(&writable.dir, true)?;
        if safe {
            return Ok((file, writable));
        }
    }
    let fallback = mount(false)?;
    Ok((inspect(&fallback.dir, false)?.0, fallback))
}

fn mount_id(file: &File) -> Option<u64> {
    let info = statx(file, "", AtFlags::EMPTY_PATH, StatxFlags::MNT_ID).ok()?;
    (info.stx_mask & StatxFlags::MNT_ID.bits() != 0).then_some(info.stx_mnt_id)
}

fn open_root(path: &Path) -> Result<File> {
    ensure!(path.is_absolute() && path != Path::new("/"), CHANGED);
    Ok(openat2(
        rustix::fs::CWD,
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS,
    )?
    .into())
}

// Only fixed, single-component names are looked up. Work relative to pinned
// descriptors so a symlink, bind mount or rename cannot point outside the drive.
fn child(parent: &File, expected: &str, flags: OFlags) -> Result<Option<File>> {
    let mut found = None;
    for item in Dir::read_from(parent)? {
        let entry = item?;
        if entry.file_name().to_bytes().eq_ignore_ascii_case(expected.as_bytes()) {
            ensure!(found.is_none(), "Ambiguous filename on the Windows drive.");
            found = Some(entry.file_name().to_owned());
        }
    }
    let Some(name) = found else { return Ok(None) };
    let fd = openat2(
        parent,
        name.as_c_str(),
        flags | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS | ResolveFlags::NO_XDEV,
    )?;
    let file = File::from(fd);
    if !flags.contains(OFlags::DIRECTORY) {
        ensure!(file.metadata()?.is_file(), CHANGED);
    }
    Ok(Some(file))
}

fn offline(root: &File) -> Result<bool> {
    let Some(mut hiber) = child(root, "hiberfil.sys", OFlags::RDONLY)? else { return Ok(true) };
    let mut header = [0; 4096];
    hiber.read_exact(&mut header)?;
    Ok(header == [0; 4096])
}

fn inspect(root: &File, write: bool) -> Result<(File, bool)> {
    const MISSING: &str = "Windows was not found on that drive. Choose another drive.";
    let mut dir = root.try_clone()?;
    for name in ["Windows", "System32", "config"] {
        dir = child(&dir, name, OFlags::DIRECTORY | OFlags::RDONLY)?.context(MISSING)?;
    }
    let file = child(&dir, "SYSTEM", OFlags::RDONLY)?.context(MISSING)?;
    crate::engine::check_header(&file)?;
    if !offline(root).unwrap_or(false) || crate::engine::check_windows(&file).is_err() {
        return Ok((file, false));
    }
    if !write {
        return Ok((file, true));
    }
    if let Ok(Some(output)) = child(&dir, "SYSTEM", OFlags::RDWR)
        && output.metadata()?.ino() == file.metadata()?.ino()
    {
        return Ok((output, true));
    }
    Ok((file, false))
}

#[cfg(test)]
mod tests;
