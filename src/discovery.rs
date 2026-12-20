//! The desktop discovers drives and opens existing files as its own user.
//! Only an unmounted block device needs the worker's scoped UDisks session.
mod volume;
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};
pub(crate) use volume::open_volume;
pub use volume::udisks_available;

use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{OFlags, major, minor};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Hive(PathBuf),
    Volume {
        device: PathBuf,
        uuid: Option<String>,
        sequence: Option<u64>,
        size: u64,
        label: String,
        encrypted: bool,
    },
}

impl Source {
    /// Validate a manual selection before offering to compare it. The session
    /// checks the actual file descriptor again before requesting permission.
    pub fn from_path(path: &Path) -> Result<Self> {
        let file = find_hive(path)?;
        let input = readonly()
            .open(&file)
            .context("Cannot read the Windows SYSTEM file. Check the drive permissions.")?;
        crate::engine::check_header(&input)?;
        Ok(Self::Hive(file))
    }

    pub fn title(&self) -> String {
        match self {
            Self::Hive(path) => installation(path)
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Windows SYSTEM".into()),
            Self::Volume { label, size, encrypted, .. } => {
                let default = if *encrypted { "BitLocker drive" } else { "NTFS drive" };
                let name = if label.is_empty() { default } else { label };
                format!("{name} · {} GB", size.div_ceil(1_000_000_000))
            }
        }
    }

    pub fn location(&self) -> String {
        match self {
            Self::Hive(p) => p,
            Self::Volume { device, .. } => device,
        }
        .display()
        .to_string()
    }

    pub fn supports_updates(&self) -> bool {
        match self {
            Self::Hive(path) => installation(path).is_some(),
            Self::Volume { .. } => true,
        }
    }

    pub fn locked(&self) -> bool {
        matches!(self, Self::Volume { encrypted: true, .. })
    }

    pub(crate) fn prepare(&self, write: bool) -> Result<Prepared> {
        match self {
            Self::Hive(path) => {
                let input = open(&find_hive(path)?, write)?;
                crate::engine::check_header(&input)?;
                Ok(Prepared::File(input))
            }
            Self::Volume { device, uuid, sequence, size, encrypted, .. } => {
                ensure!(list()?.contains(self), CHANGED);
                let meta = device.metadata().context(CHANGED)?;
                ensure!(meta.file_type().is_block_device(), CHANGED);
                Ok(Prepared::Volume(VolumeRequest {
                    number: meta.rdev(),
                    sequence: *sequence,
                    uuid: uuid.clone(),
                    size: *size,
                    encrypted: *encrypted,
                    write,
                }))
            }
        }
    }
}

pub(crate) enum Prepared {
    File(File),
    Volume(VolumeRequest),
}

const CHANGED: &str = "The selected drive changed. Refresh and choose it again.";

// Only a block identity and write consent cross the privilege boundary.
// The worker resolves the identity independently. Never accept a client path.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VolumeRequest {
    number: u64,
    sequence: Option<u64>,
    uuid: Option<String>,
    size: u64,
    encrypted: bool,
    write: bool,
}

// A BitLocker device can lack a visible filesystem UUID. On kernels with
// diskseq, detect hot swaps even when the new disk reuses the same /dev node.
fn disk_sequence(number: u64) -> Option<u64> {
    let node = PathBuf::from(format!("/sys/dev/block/{}:{}", major(number), minor(number)));
    let file = if node.join("partition").exists() { "../diskseq" } else { "diskseq" };
    fs::read_to_string(node.join(file)).ok()?.trim().parse().ok()
}

fn component(parent: &Path, name: &str) -> Option<PathBuf> {
    let expected = parent.join(name);
    if expected.symlink_metadata().is_ok() {
        return Some(expected);
    }
    fs::read_dir(parent)
        .ok()?
        .flatten()
        .find(|e| e.file_name().eq_ignore_ascii_case(name))
        .map(|e| e.path())
}

fn find_hive(path: &Path) -> Result<PathBuf> {
    if path.is_file() {
        return Ok(path.to_owned());
    }
    let parts = ["Windows", "System32", "config", "SYSTEM"];
    for start in 0..parts.len() {
        let selected =
            parts[start..].iter().try_fold(path.to_owned(), |parent, name| component(&parent, name));
        if let Some(file) = selected
            && file.is_file()
        {
            return Ok(file);
        }
    }
    bail!("Choose your Windows drive, Windows folder or SYSTEM registry file.")
}

fn installation(path: &Path) -> Option<&Path> {
    let mut root = path;
    for part in ["SYSTEM", "config", "System32", "Windows"] {
        if !root.file_name()?.eq_ignore_ascii_case(part) {
            return None;
        }
        root = root.parent()?;
    }
    Some(root)
}

fn fully_off(root: &Path) -> Result<bool> {
    // Like ntfs-3g, fail closed on an unreadable or nonzero hibernation header.
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_name().eq_ignore_ascii_case("hiberfil.sys") {
            if !entry.file_type()?.is_file() {
                return Ok(false);
            }
            let mut header = [0; 4096];
            readonly().open(entry.path())?.read_exact(&mut header)?;
            return Ok(header == [0; 4096]);
        }
    }
    Ok(true)
}

fn readonly() -> OpenOptions {
    let mut options = File::options();
    options.read(true).custom_flags((OFlags::NONBLOCK | OFlags::NOFOLLOW).bits() as i32);
    options
}

fn open(path: &Path, allow_updates: bool) -> Result<File> {
    ensure!(path.symlink_metadata()?.is_file(), "Select the original SYSTEM file.");
    let path = path.canonicalize()?;
    if allow_updates
        && let Some(root) = installation(&path)
        && fully_off(root).unwrap_or(false)
        && let Ok(file) = readonly().write(true).open(&path)
    {
        return Ok(file);
    }
    readonly().open(path).context("Cannot read the Windows file. Check the drive permissions.")
}

#[derive(Default)]
pub struct Counts {
    pub classic: usize,
    pub low_energy: usize,
    pub dual: usize,
    pub incomplete: usize,
}

pub fn check(path: &Path) -> Result<Counts> {
    let file = readonly().open(find_hive(path)?)?;
    crate::engine::check_windows(&file)
}

#[derive(Deserialize)]
struct Block {
    path: PathBuf,
    pkname: Option<PathBuf>,
    label: Option<String>,
    uuid: Option<String>,
    fstype: Option<String>,
    size: u64,
    #[serde(default)]
    mountpoints: Vec<Option<PathBuf>>,
}

fn blocks() -> Result<Vec<Block>> {
    #[derive(Deserialize)]
    struct Output {
        blockdevices: Vec<Block>,
    }
    let command = Command::new("/usr/bin/lsblk")
        .args(["--list", "--json", "--bytes", "-o", "PATH,PKNAME,LABEL,UUID,FSTYPE,SIZE,MOUNTPOINTS"])
        .output()?;
    ensure!(command.status.success(), "Could not list drives. Choose a folder instead.");
    Ok(serde_json::from_slice::<Output>(&command.stdout)?.blockdevices)
}

fn is_ntfs(fs: &str) -> bool {
    matches!(fs, "ntfs" | "ntfs3" | "fuseblk")
}

fn sources(volumes: Vec<Block>) -> Vec<Source> {
    // lsblk also lists the encrypted parent when a desktop has already
    // unlocked it. Offer the usable NTFS child once, under its own identity.
    let mapped: std::collections::HashSet<_> = volumes
        .iter()
        .filter(|b| b.fstype.as_deref().is_some_and(|fs| is_ntfs(&fs.to_ascii_lowercase())))
        .filter_map(|b| b.pkname.as_ref()?.file_name().map(ToOwned::to_owned))
        .collect();
    let mut result = Vec::new();
    for volume in volumes {
        let fs = volume.fstype.unwrap_or_default().to_ascii_lowercase();
        let encrypted = fs == "bitlocker";
        if (!encrypted && !is_ntfs(&fs))
            || (encrypted && volume.path.file_name().is_some_and(|name| mapped.contains(name)))
        {
            continue;
        }
        if volume.mountpoints.iter().any(Option::is_some) {
            for mount in volume.mountpoints.iter().flatten() {
                if let Ok(path) = find_hive(mount)
                    && !result.contains(&Source::Hive(path.clone()))
                {
                    result.push(Source::Hive(path));
                }
            }
        } else if volume.size > 4_000_000_000 {
            result.push(Source::Volume {
                sequence: volume.path.metadata().ok().and_then(|meta| disk_sequence(meta.rdev())),
                device: volume.path,
                uuid: volume.uuid,
                size: volume.size,
                label: crate::clean_name(&volume.label.unwrap_or_default()),
                encrypted,
            });
        }
    }
    result.sort_by_key(|s| match s {
        Source::Hive(_) => (0, 0),
        Source::Volume { encrypted, size, .. } => (1 + *encrypted as u64, u64::MAX - size),
    });
    result
}

pub fn list() -> Result<Vec<Source>> {
    Ok(sources(blocks()?))
}

pub fn paired_count() -> Option<usize> {
    let output = Command::new("/usr/bin/timeout")
        .args(["4", "/usr/bin/bluetoothctl", "devices", "Paired"])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    let text = std::str::from_utf8(&output.stdout).ok()?;
    output.status.success().then(|| text.lines().filter(|s| s.starts_with("Device ")).count())
}

#[cfg(test)]
mod tests;
