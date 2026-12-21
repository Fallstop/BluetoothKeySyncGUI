//! Portable preferences for saved records. File paths, defaults and proposed
//! changes all stay in the desktop or CLI. Only a reviewed Selection can cross
//! into the worker. There is no generic "serialize the report" path.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use rustix::fs::OFlags;
use serde::{Deserialize, Deserializer, Serialize, de};
use tempfile::NamedTempFile;

use crate::{
    Address, Device, Direction,
    Direction::{ToLinux, ToWindows},
    Id, Operation, Report, Selection, Setting, SettingEdit, Transport,
};

const MAX_SIZE: usize = 8 * 1024 * 1024;
const FORMAT: &str = "keyway.bluetooth";
const VERSION: u32 = 1;
const INVALID: &str = "Choose a valid Keyway configuration file.";
const TOO_LARGE: &str = "Configuration exceeds 8 MB. Select fewer devices.";
const EMPTY: &str = "Select at least one saved device.";

// A null field explicitly restores a system default. An omitted field is
// untouched. Retain the native field names used by the CLI on each system.
type Fields = BTreeMap<Setting, Option<String>>;

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    #[serde(with = "mac")]
    adapter: Address,
    #[serde(with = "mac")]
    address: Address,
    pub name: String,
    pub transport: Transport,
    #[serde(deserialize_with = "unique_fields")]
    settings: Fields,
}

impl Record {
    pub fn id(&self) -> Id {
        Id { adapter: self.adapter, address: self.address }
    }

    fn from_device(d: &Device, side: Direction) -> Self {
        let mut settings = Fields::new();
        if d.settings.unavailable.is_none() {
            for field in Setting::ALL {
                if field == Setting::DeviceAddress || !field.supports(side, d) {
                    continue;
                }
                let value = d.settings.values.get(&field);
                if value.is_none() && field == Setting::AddressType
                    || value.is_some_and(|v| field.normalize(v).is_err())
                {
                    continue;
                }
                settings.insert(field, value.cloned());
            }
        }
        Self {
            adapter: d.id.adapter,
            address: d.id.address,
            name: d.label(),
            transport: d.transport,
            settings,
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct Configuration {
    format: String,
    version: u32,
    pub windows: Vec<Record>,
    pub linux: Vec<Record>,
}

pub(crate) struct Restore {
    pub plan: Selection,
    pub skipped: BTreeMap<(Direction, Id), &'static str>,
    pub unchanged: usize,
}

impl Configuration {
    pub fn capture(report: &Report) -> Self {
        let records = |side| {
            let mut saved: Vec<_> =
                report.devices(side).map(|d| Record::from_device(d, side)).collect();
            saved.sort_by_key(Record::id);
            saved
        };
        Self {
            format: FORMAT.into(),
            version: VERSION,
            windows: records(ToWindows),
            linux: records(ToLinux),
        }
    }

    pub fn len(&self) -> usize {
        self.windows.len() + self.linux.len()
    }

    pub fn retain(&mut self, include: impl Fn(Direction, Id) -> bool) {
        self.windows.retain(|r| include(ToWindows, r.id()));
        self.linux.retain(|r| include(ToLinux, r.id()));
    }

    fn records(&self) -> impl Iterator<Item = (Direction, &Record)> {
        self.windows.iter().map(|r| (ToWindows, r)).chain(self.linux.iter().map(|r| (ToLinux, r)))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(self.len() > 0, EMPTY);
        ensure!(
            path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")),
            "Use a .json filename."
        );
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        ensure!(bytes.len() <= MAX_SIZE, TOO_LARGE);
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let mut file = NamedTempFile::new_in(parent).context("Choose a writable folder.")?;
        file.write_all(&bytes)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(path).context("Choose a new filename in a writable folder.")?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let file = File::options()
            .read(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(path)
            .context("Cannot open this configuration.")?;
        let meta = file.metadata()?;
        ensure!(meta.is_file(), INVALID);
        ensure!(meta.len() <= MAX_SIZE as u64, TOO_LARGE);
        let mut bytes = Vec::new();
        file.take(MAX_SIZE as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_SIZE, TOO_LARGE);
        let mut config: Self = serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!(INVALID))?;
        ensure!(
            config.format == FORMAT && config.version == VERSION,
            "Unsupported Keyway file version."
        );
        ensure!(config.len() > 0, EMPTY);
        for entries in [&mut config.windows, &mut config.linux] {
            let mut seen = BTreeSet::new();
            for record in entries {
                ensure!(seen.insert(record.id()), "Duplicate device in the configuration.");
                record.name = crate::clean_name(&record.name);
                for (&key, value) in &mut record.settings {
                    ensure!(key != Setting::DeviceAddress, "Edit addresses in device settings.");
                    if let Some(text) = value {
                        *text =
                            key.normalize(text).with_context(|| format!("Invalid {}.", key.label()))?;
                    } else {
                        ensure!(key != Setting::AddressType, "An address type cannot be reset.");
                    }
                }
            }
        }
        Ok(config)
    }

    /// Select existing records by both hardware addresses. A file cannot
    /// create, move or remove a pairing. Preserve every queued user choice.
    pub fn restore(&self, report: &Report, queue: &Selection) -> Result<Restore> {
        ensure!(self.len() > 0, EMPTY);
        let mut result = Restore { plan: queue.clone(), skipped: BTreeMap::new(), unchanged: 0 };
        for (side, record) in self.records() {
            let id = record.id();
            let Ok(device) = report.device(id, side) else {
                result.skipped.insert((side, id), "Missing");
                continue;
            };
            let skip = if device.transport != record.transport {
                Some("Different type")
            } else if device.settings.unavailable.is_some() {
                Some("Unavailable")
            } else if side == ToWindows && report.read_only.is_some() {
                Some("Read-only")
            } else if queue
                .actions
                .iter()
                .any(|a| a.id == id && a.target == side && a.operation == Operation::Remove)
            {
                Some("Removing")
            } else if record.settings.is_empty() {
                Some("No settings")
            } else {
                None
            };
            if let Some(reason) = skip {
                result.skipped.insert((side, id), reason);
                continue;
            }
            let before = result.plan.len();
            for (&field, value) in &record.settings {
                ensure!(
                    field.supports(side, device),
                    "{} · {} is unavailable.",
                    side.target(),
                    field.label()
                );
                if device.settings.values.get(&field) == value.as_ref() {
                    continue;
                }
                let found =
                    queue.settings.iter().find(|e| e.id == id && e.target == side && e.field == field);
                if let Some(edit) = found {
                    ensure!(
                        &edit.value == value,
                        "{} · {} conflicts with a queued edit.",
                        side.target(),
                        field.label()
                    );
                    continue;
                }
                result.plan.settings.push(SettingEdit {
                    id,
                    target: side,
                    field,
                    value: value.clone(),
                });
            }
            if result.plan.len() == before {
                result.unchanged += 1;
            }
        }
        report.validate_settings(&result.plan)?;
        Ok(result)
    }
}

mod mac {
    use super::*;
    pub fn serialize<S: serde::Serializer>(
        address: &Address,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(address)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Address, D::Error> {
        String::deserialize(d)?.parse().map_err(|_| de::Error::custom(INVALID))
    }
}

// Deserializing directly into a map would quietly accept the last of two
// contradictory entries in a hand-edited file.
fn unique_fields<'de, D: Deserializer<'de>>(d: D) -> Result<Fields, D::Error> {
    struct Visitor;
    impl<'de> de::Visitor<'de> for Visitor {
        type Value = Fields;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a set of device preferences")
        }
        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
            let mut fields = Fields::new();
            while let Some((key, value)) = map.next_entry()? {
                if fields.insert(key, value).is_some() {
                    return Err(de::Error::custom("duplicate setting"));
                }
            }
            Ok(fields)
        }
    }
    d.deserialize_map(Visitor)
}
