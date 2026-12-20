//! The worker is already authorized by polkit. Never ask UDisks to start
//! another authentication dialog, including on cleanup and read-only retries.
use std::{
    collections::HashMap,
    fs::{self, File},
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use zbus::{
    blocking::{Connection, Proxy, connection::Builder, fdo::DBusProxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};
use zeroize::Zeroizing;

use super::{CHANGED, VolumeRequest, disk_sequence, is_ntfs, mount_id, open_root};

const UDISKS: &str = "org.freedesktop.UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const ENCRYPTED: &str = "org.freedesktop.UDisks2.Encrypted";
const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
const UNAVAILABLE: &str =
    "Drive access needs UDisks2. Install it or open the drive in your file manager, then refresh.";
const UNLOCK_HELP: &str =
    "UDisks2 couldn’t unlock this drive. Check BitLocker support in your disk manager, then refresh.";
const MOUNT_FAILED: &str = "Could not mount the Windows drive. Restart Windows into Linux, or open it in your file manager and refresh.";

fn options() -> HashMap<&'static str, Value<'static>> {
    HashMap::from([("auth.no_user_interaction", Value::Bool(true))])
}

/// Check for a running or D-Bus activated service without starting it.
pub fn udisks_available() -> Result<bool> {
    let bus = Builder::system()?.method_timeout(Duration::from_secs(4)).build()?;
    let dbus = DBusProxy::new(&bus)?;
    Ok(dbus.name_has_owner(UDISKS.try_into()?)?
        || dbus.list_activatable_names()?.iter().any(|name| name.as_str() == UDISKS))
}

// The daemon uses Failed for both rejected input and some backend errors.
// A missing driver will not be helped by submitting the same input again.
fn can_retry(name: &str, detail: Option<&str>) -> bool {
    if name != "org.freedesktop.UDisks2.Error.Failed" {
        return false;
    }
    let text = detail.unwrap_or_default().to_ascii_lowercase();
    ![
        "not supported",
        "unsupported",
        "not available",
        "not loaded",
        "not implemented",
        "no such device",
        "device-mapper",
        "device is busy",
    ]
    .iter()
    .any(|reason| text.contains(reason))
}

#[derive(Clone)]
pub(super) struct Drive {
    bus: Connection,
    path: OwnedObjectPath,
    number: u64,
    sequence: Option<u64>,
    size: u64,
    uuid: String,
}

impl Drive {
    pub(super) fn connect(device: &Path, request: &VolumeRequest) -> Result<Self> {
        let bus = Builder::system()
            .context(UNAVAILABLE)?
            .method_timeout(Duration::from_secs(75))
            .build()
            .context(UNAVAILABLE)?;
        let manager = Proxy::new(
            &bus,
            UDISKS,
            "/org/freedesktop/UDisks2/Manager",
            "org.freedesktop.UDisks2.Manager",
        )
        .context(UNAVAILABLE)?;
        let spec = HashMap::from([("path", Value::from(device.to_str().context(CHANGED)?))]);
        let mut paths: Vec<OwnedObjectPath> =
            manager.call("ResolveDevice", &(spec, options())).context(UNAVAILABLE)?;
        ensure!(paths.len() == 1, CHANGED);
        let drive = Self {
            bus: bus.clone(),
            path: paths.pop().context(CHANGED)?,
            number: request.number,
            sequence: request.sequence,
            size: request.size,
            uuid: request.uuid.clone().unwrap_or_default(),
        };
        drive.identity()?;
        Ok(drive)
    }

    fn interface(&self, name: &'static str) -> zbus::Result<Proxy<'_>> {
        Proxy::new(&self.bus, UDISKS, self.path.as_ref(), name)
    }

    fn identity(&self) -> Result<Proxy<'_>> {
        let block = self.interface(BLOCK)?;
        ensure!(
            block.get_property::<u64>("DeviceNumber")? == self.number
                && block.get_property::<u64>("Size")? == self.size
                && disk_sequence(self.number) == self.sequence
                && block.get_property::<String>("IdUUID")?.eq_ignore_ascii_case(&self.uuid),
            CHANGED
        );
        Ok(block)
    }

    fn encrypted(&self) -> Result<Proxy<'_>> {
        ensure!(
            self.identity()?.get_property::<String>("IdType")?.eq_ignore_ascii_case("BitLocker"),
            CHANGED
        );
        Ok(self.interface(ENCRYPTED)?)
    }

    pub(super) fn unlock(
        &self,
        write: bool,
        mut ask: impl FnMut(bool) -> Result<Zeroizing<String>>,
    ) -> Result<(Drive, Mapping)> {
        let mut retry = false;
        loop {
            let current = self
                .encrypted()?
                .get_property::<OwnedObjectPath>("CleartextDevice")
                .context(UNLOCK_HELP)?;
            ensure!(
                current.as_str() == "/",
                "This drive is already unlocked. Refresh and choose its Windows volume."
            );
            let secret = ask(retry)?;
            ensure!(
                !secret.is_empty() && !secret.contains('\0'),
                "Enter a BitLocker password or recovery key."
            );
            // Re-identify the volume after waiting for user input. Never
            // submit an empty credential (UDisks may consult crypttab).
            let encrypted = self.encrypted()?;
            ensure!(
                encrypted.get_property::<OwnedObjectPath>("CleartextDevice")?.as_str() == "/",
                CHANGED
            );
            let mut opts = options();
            opts.insert("read-only", Value::Bool(!write));
            let result = encrypted.call::<_, _, OwnedObjectPath>("Unlock", &(secret.as_str(), opts));
            drop(secret);
            match result {
                Ok(path) => return Mapping::acquire(self.clone(), path),
                // Don't expose raw D-Bus diagnostics. A retry always
                // requires a new, explicit submission from the user.
                Err(zbus::Error::MethodError(name, detail, _))
                    if can_retry(name.as_str(), detail.as_deref()) =>
                {
                    retry = true
                }
                Err(_) => bail!(UNLOCK_HELP),
            }
        }
    }

    fn mounted_at(&self, root: &Path) -> Result<bool> {
        let points: Vec<Vec<u8>> = self.interface(FILESYSTEM)?.get_property("MountPoints")?;
        Ok(points.iter().any(|p| p.strip_suffix(&[0]).unwrap_or(p) == root.as_os_str().as_bytes()))
    }

    pub(super) fn mount(&self, write: bool) -> Result<Mount> {
        let block = self.identity()?;
        ensure!(
            is_ntfs(&block.get_property::<String>("IdType")?.to_ascii_lowercase()),
            "The unlocked drive does not contain an NTFS filesystem."
        );
        // UDisks ignores caller mount options on fstab devices, including ro.
        type Configuration = Vec<(String, HashMap<String, OwnedValue>)>;
        let config: Configuration = block.get_property("Configuration")?;
        ensure!(
            !config.iter().any(|(kind, _)| kind == "fstab"),
            "Your system manages this mount. Open the drive in your file manager, then refresh."
        );
        let filesystem = self.interface(FILESYSTEM)?;
        ensure!(filesystem.get_property::<Vec<Vec<u8>>>("MountPoints")?.is_empty(), CHANGED);
        let mut opts = options();
        opts.insert(
            "options",
            Value::from(if write { "rw,nosuid,nodev,noexec" } else { "ro,nosuid,nodev,noexec" }),
        );
        let path: String = filesystem.call("Mount", &(opts,)).context(MOUNT_FAILED)?;
        let root = PathBuf::from(path);
        let dir = open_root(&root)?;
        let id = mount_id(&dir).context(
            "This system cannot verify the mount. Open the drive in your file manager, then refresh.",
        )?;
        let owner = Owner { drive: self.clone(), root, id };
        let mount = Mount { dir, owner: Some(owner) };
        let owner = mount.owner.as_ref().context(CHANGED)?;
        ensure!(
            self.mounted_at(&owner.root)?
                && valid_mount(&String::from_utf8_lossy(&fs::read("/proc/self/mountinfo")?), id, write),
            MOUNT_FAILED
        );
        Ok(mount)
    }
}

fn valid_mount(info: &str, id: u64, write: bool) -> bool {
    info.lines().any(|line| {
        let Some((left, right)) = line.split_once(" - ") else { return false };
        let mut fields = left.split_ascii_whitespace();
        if fields.next().and_then(|v| v.parse().ok()) != Some(id)
            || fields.nth(2) != Some("/")
            || !right.split_ascii_whitespace().next().is_some_and(is_ntfs)
        {
            return false;
        }
        let Some(flags) = fields.nth(1) else { return false };
        ["nosuid", "nodev", "noexec", if write { "rw" } else { "ro" }]
            .iter()
            .all(|required| flags.split(',').any(|f| &f == required))
    })
}

pub(super) struct Mapping {
    parent: Drive,
    path: OwnedObjectPath,
    identity: Option<(u64, Option<u64>)>,
}

impl Mapping {
    fn acquire(parent: Drive, path: OwnedObjectPath) -> Result<(Drive, Self)> {
        // Own the cleanup from the moment Unlock returns, including errors
        // while identifying or probing the newly exposed filesystem.
        let mut mapping = Self { parent, path, identity: None };
        let block = mapping.block()?;
        let number = block.get_property("DeviceNumber")?;
        let sequence = disk_sequence(number);
        let clear = Drive {
            bus: mapping.parent.bus.clone(),
            path: mapping.path.clone(),
            number,
            sequence,
            size: block.get_property("Size")?,
            uuid: block.get_property("IdUUID")?,
        };
        drop(block);
        mapping.identity = Some((number, sequence));
        Ok((clear, mapping))
    }

    fn block(&self) -> Result<Proxy<'_>> {
        let block = Proxy::new(&self.parent.bus, UDISKS, self.path.as_ref(), BLOCK)?;
        ensure!(
            block.get_property::<OwnedObjectPath>("CryptoBackingDevice")? == self.parent.path,
            CHANGED
        );
        Ok(block)
    }

    fn release(&self) -> Result<()> {
        let encrypted = self.parent.encrypted()?;
        if encrypted.get_property::<OwnedObjectPath>("CleartextDevice")? == self.path {
            let block = self.block()?;
            if let Some((number, sequence)) = self.identity {
                ensure!(
                    block.get_property::<u64>("DeviceNumber")? == number
                        && disk_sequence(number) == sequence,
                    CHANGED
                );
            }
            encrypted.call::<_, _, ()>("Lock", &(options(),))?;
        }
        Ok(())
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

// The directory descriptor closes before the unmount guard runs.
pub(super) struct Mount {
    pub(super) dir: File,
    pub(super) owner: Option<Owner>,
}

pub(super) struct Owner {
    drive: Drive,
    root: PathBuf,
    id: u64,
}

impl Owner {
    fn release(&self) -> Result<()> {
        self.drive.identity()?;
        if self.drive.mounted_at(&self.root)? && mount_id(&open_root(&self.root)?) == Some(self.id) {
            self.drive.interface(FILESYSTEM)?.call::<_, _, ()>("Unmount", &(options(),))?;
        }
        Ok(())
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.release();
    }
}

#[cfg(test)]
mod tests;
