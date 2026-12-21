//! The only manually editable device fields. All callers, including the
//! privileged worker, validate the same typed list and final combinations.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{Address, Device, Direction, Id, Operation, Report, Selection, Transport, clean_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Setting {
    Alias,
    Name,
    LeName,
    FriendlyName,
    Trusted,
    Blocked,
    Wake,
    Bearer,
    LastBearer,
    Icon,
    Class,
    Appearance,
    IdSource,
    Vendor,
    Product,
    Version,
    MinInterval,
    MaxInterval,
    Latency,
    Timeout,
    #[serde(rename = "address")]
    DeviceAddress,
    AddressType,
}

pub type Values = BTreeMap<Setting, String>;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub values: Values,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingEdit {
    pub id: Id,
    pub target: Direction,
    pub field: Setting,
    /// None removes a preference, restoring the system default.
    pub value: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Text,
    Switch,
    Choice(&'static [(&'static str, &'static str)]),
    Number(u32, u32),
}

use Setting::*;

impl Setting {
    pub const ALL: [Self; 22] = [
        Alias,
        Name,
        LeName,
        FriendlyName,
        Trusted,
        Blocked,
        Wake,
        Bearer,
        LastBearer,
        Icon,
        Class,
        Appearance,
        IdSource,
        Vendor,
        Product,
        Version,
        MinInterval,
        MaxInterval,
        Latency,
        Timeout,
        DeviceAddress,
        AddressType,
    ];
    pub const LOCATION: [Self; 2] = [DeviceAddress, AddressType];
    pub const TIMING: [Self; 4] = [MinInterval, MaxInterval, Latency, Timeout];
    pub const HARDWARE: [Self; 4] = [IdSource, Vendor, Product, Version];

    pub fn key(self) -> &'static str {
        match self {
            Alias => "alias",
            Name => "name",
            LeName => "le-name",
            FriendlyName => "friendly-name",
            Trusted => "trusted",
            Blocked => "blocked",
            Wake => "wake",
            Bearer => "bearer",
            LastBearer => "last-bearer",
            Icon => "icon",
            Class => "class",
            Appearance => "appearance",
            IdSource => "id-source",
            Vendor => "vendor",
            Product => "product",
            Version => "version",
            MinInterval => "min-interval",
            MaxInterval => "max-interval",
            Latency => "latency",
            Timeout => "timeout",
            DeviceAddress => "address",
            AddressType => "address-type",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Alias => "Nickname",
            Name => "Device name",
            LeName => "Low Energy name",
            FriendlyName => "Friendly name",
            Trusted => "Trusted",
            Blocked => "Blocked",
            Wake => "Wake computer",
            Bearer => "Connect using",
            LastBearer => "Last connection",
            Icon => "App icon",
            Class => "Device class",
            Appearance => "LE appearance",
            IdSource => "ID source",
            Vendor => "Vendor ID",
            Product => "Product ID",
            Version => "Device version",
            MinInterval => "Minimum interval",
            MaxInterval => "Maximum interval",
            Latency => "Peripheral latency",
            Timeout => "Supervision timeout",
            DeviceAddress => "Device address",
            AddressType => "LE address type",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Alias => "Your own name for this device on Linux.",
            Name => "Saved name. The device may update it on reconnect.",
            LeName => "Name cached by Windows for Low Energy.",
            FriendlyName => "Local display name in the Windows device cache.",
            Trusted => "Allow connections without asking each time.",
            Blocked => "Reject connections from this device.",
            Wake => "Allow waking from sleep on supported hardware.",
            Bearer => "Which connection to try first on dual-mode devices.",
            LastBearer => "Remember Classic or LE until the next connection.",
            Icon => "Shown in this app. System icons can differ.",
            Class => "Classic device type, up to 0xFFFFFF.",
            Appearance => "Bluetooth appearance code, up to 0xFFFF.",
            IdSource => "Registry that assigned the vendor ID.",
            Vendor => "Manufacturer code, up to 0xFFFF.",
            Product => "Model code, up to 0xFFFF.",
            Version => "Product revision, up to 0xFFFF.",
            MinInterval | MaxInterval => "6–3200 units of 1.25 milliseconds.",
            Latency => "0–499 connection events the device can skip.",
            Timeout => "10–3200 units of 10 milliseconds.",
            DeviceAddress => "Saved address on this system. The accessory keeps its hardware address.",
            AddressType => "Use the identity address, never a temporary private address.",
        }
    }

    pub fn control(self) -> Control {
        match self {
            Alias | Name | LeName | FriendlyName | Icon | DeviceAddress => Control::Text,
            AddressType => Control::Choice(&[("public", "Public"), ("static", "Static random")]),
            Trusted | Blocked | Wake => Control::Switch,
            Bearer => Control::Choice(&[
                ("last-used", "Last used"),
                ("last-seen", "Last seen"),
                ("bredr", "Classic"),
                ("le", "LE"),
            ]),
            LastBearer => Control::Choice(&[("bredr", "Classic"), ("le", "LE")]),
            IdSource => Control::Choice(&[("1", "Bluetooth"), ("2", "USB")]),
            Class => Control::Number(0, 0xffffff),
            Appearance | Vendor | Product | Version => Control::Number(0, 65535),
            MinInterval | MaxInterval => Control::Number(6, 3200),
            Latency => Control::Number(0, 499),
            Timeout => Control::Number(10, 3200),
        }
    }

    pub fn parse(key: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|f| f.key() == key)
            .context("Unknown setting. Use 'settings' to list editable fields.")
    }

    pub fn supports(self, target: Direction, device: &Device) -> bool {
        let linux = target == Direction::ToLinux;
        let le = matches!(device.transport, Transport::LowEnergy | Transport::Dual);
        let classic = matches!(device.transport, Transport::Classic | Transport::Dual);
        match self {
            Alias | Trusted | Blocked | Wake | Icon | IdSource | Vendor | Product | Version => linux,
            Bearer | LastBearer => linux && device.transport == Transport::Dual,
            MinInterval | MaxInterval | Latency | Timeout => linux && le,
            Name => linux || classic || device.settings.values.contains_key(&Name),
            LeName => !linux && le,
            FriendlyName => !linux,
            Class => classic || device.settings.values.contains_key(&Class),
            Appearance => le || device.settings.values.contains_key(&Appearance),
            DeviceAddress => {
                device.problem.is_none() && device.settings.values.contains_key(&DeviceAddress)
            }
            AddressType => le && DeviceAddress.supports(target, device),
        }
    }

    pub fn normalize(self, input: &str) -> Result<String> {
        let value = input.trim();
        if self == DeviceAddress {
            return value
                .parse::<Address>()
                .map(|a| a.to_string())
                .map_err(|_| anyhow::anyhow!("Use a Bluetooth address like C2:B0:34:17:00:01."));
        }
        match self.control() {
            Control::Text => {
                ensure!(
                    !value.is_empty()
                        && value.len() <= 248
                        && clean_name(input) == value
                        && !input.chars().any(char::is_control),
                    "Use 1–96 characters on one line, up to 248 bytes."
                );
                if self == Icon {
                    ensure!(
                        value.len() <= 64
                            && value
                                .bytes()
                                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
                        "Use an icon name with letters, numbers, underscores or dashes."
                    );
                }
                Ok(value.to_owned())
            }
            Control::Switch => match value.to_ascii_lowercase().as_str() {
                "yes" | "true" | "1" | "on" => Ok("true".into()),
                "no" | "false" | "0" | "off" => Ok("false".into()),
                _ => anyhow::bail!("Choose on or off for {}.", self.label()),
            },
            Control::Choice(choices) => choices
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(value))
                .map(|(v, _)| v.to_string())
                .with_context(|| {
                    format!(
                        "Choose {}.",
                        choices.iter().map(|(key, _)| *key).collect::<Vec<_>>().join(", ")
                    )
                }),
            Control::Number(low, high) => {
                let number =
                    if let Some(hex) = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
                        u32::from_str_radix(hex, 16)
                    } else {
                        value.parse()
                    };
                let v = number.ok().filter(|v| (low..=high).contains(v)).with_context(|| {
                    format!("{} needs a whole number from {low} to {high}.", self.label())
                })?;
                Ok(v.to_string())
            }
        }
    }

    pub fn display(self, value: Option<&str>) -> String {
        let Some(v) = value else { return "Default".into() };
        match self.control() {
            Control::Switch => {
                if v == "true" {
                    "On".into()
                } else {
                    "Off".into()
                }
            }
            Control::Choice(options) => {
                options.iter().find(|(k, _)| *k == v).map_or(v, |(_, label)| *label).to_owned()
            }
            Control::Number(..) => match v.parse::<u32>() {
                Ok(n) if self == Class => format!("0x{n:06X}"),
                Ok(n) if matches!(self, Vendor | Product | Appearance | Version) => {
                    format!("0x{n:04X}")
                }
                Ok(n) if matches!(self, MinInterval | MaxInterval) => {
                    format!("{n} · {} ms", n as f64 * 1.25)
                }
                Ok(n) if self == Timeout => format!("{n} · {} ms", u64::from(n) * 10),
                _ => v.to_owned(),
            },
            Control::Text => v.to_owned(),
        }
    }
}

impl Settings {
    /// The worker verifies transport address metadata separately from the
    /// ordinary preference map, including for dual-mode Windows records.
    pub(crate) fn edited_preferences(
        &self,
        edits: &[SettingEdit],
        id: Id,
        target: Direction,
    ) -> Values {
        let mut values = self.edited(edits, id, target);
        for field in Setting::LOCATION {
            values.remove(&field);
        }
        values
    }

    pub fn edited(&self, edits: &[SettingEdit], id: Id, target: Direction) -> Values {
        let mut values = self.values.clone();
        for edit in edits.iter().filter(|e| e.id == id && e.target == target) {
            if let Some(v) = &edit.value {
                values.insert(edit.field, v.clone());
            } else {
                values.remove(&edit.field);
            }
        }
        values
    }
}

impl Selection {
    pub(crate) fn destination(&self, id: Id, target: Direction) -> Result<Id> {
        let Some(edit) =
            self.settings.iter().find(|e| e.target == target && e.id == id && e.field == DeviceAddress)
        else {
            return Ok(id);
        };
        let address =
            edit.value.as_deref().and_then(|v| v.parse().ok()).context("Enter a device address.")?;
        Ok(Id { address, ..id })
    }

    pub(crate) fn moving(&self, id: Id) -> bool {
        self.settings.iter().any(|e| e.id == id && Setting::LOCATION.contains(&e.field))
    }

    pub fn len(&self) -> usize {
        self.actions.len() + self.links.len() + self.settings.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Keep the reviewed queue valid when removing a member of a linked
    /// group. Independent changes on the same device remain intact.
    pub fn drop_setting(&mut self, report: &Report, index: usize) -> usize {
        if index >= self.settings.len() {
            return 0;
        }
        let before = self.settings.len();
        let edit = self.settings.remove(index);
        if report.validate_settings(self).is_err() {
            let linked: &[Setting] = if Setting::TIMING.contains(&edit.field) {
                &Setting::TIMING
            } else if Setting::HARDWARE.contains(&edit.field) {
                &Setting::HARDWARE
            } else if matches!(edit.field, Bearer | LastBearer) {
                &[Bearer, LastBearer]
            } else if Setting::LOCATION.contains(&edit.field) {
                &Setting::LOCATION
            } else {
                return 1;
            };
            self.settings
                .retain(|s| s.id != edit.id || s.target != edit.target || !linked.contains(&s.field));
        }
        before - self.settings.len()
    }

    pub fn stage_setting(
        &mut self,
        device: &Device,
        target: Direction,
        field: Setting,
        value: Option<&str>,
    ) -> Result<()> {
        ensure!(field.supports(target, device), "{} is unavailable on this device.", field.label());
        ensure!(!Setting::LOCATION.contains(&field) || value.is_some(), "Addresses cannot be reset.");
        let value = value.map(|text| field.normalize(text)).transpose()?;
        self.settings
            .retain(|edit| edit.target != target || edit.id != device.id || edit.field != field);
        if value.as_ref() != device.settings.values.get(&field) {
            self.settings.push(SettingEdit { target, id: device.id, field, value });
        }
        Ok(())
    }
}

impl Report {
    /// Each saved record appears once. Suggestions are views of two single
    /// records, never additional copies of either pairing.
    pub(crate) fn devices(&self, side: Direction) -> impl Iterator<Item = &Device> {
        let single = if side == Direction::ToWindows { &self.windows_only } else { &self.linux_only };
        single.iter().chain(
            self.pairs.iter().map(move |pair| {
                if side == Direction::ToWindows { &pair.windows } else { &pair.linux }
            }),
        )
    }

    pub fn device(&self, id: Id, target: Direction) -> Result<&Device> {
        self.devices(target)
            .find(|device| device.id == id)
            .context("No saved pairing on that system. Compare again.")
    }

    pub fn editable(&self, plan: &Selection, id: Id, target: Direction) -> Result<&Device> {
        if plan.adding(id, target) {
            return self
                .additions
                .iter()
                .find(|(side, d)| *side == target && d.id == id)
                .map(|(_, d)| d)
                .context("No preview is available for this addition.");
        }
        self.device(id, target)
    }

    pub(crate) fn validate_settings(&self, plan: &Selection) -> Result<()> {
        let mut seen = BTreeSet::new();
        let mut groups = BTreeSet::new();
        for edit in &plan.settings {
            let SettingEdit { id, target, field, ref value } = *edit;
            let device = self.editable(plan, id, target)?;
            if let Some(reason) = &device.settings.unavailable {
                anyhow::bail!("{reason}");
            }
            ensure!(seen.insert((id, target, field)), "Duplicate setting in the queue.");
            ensure!(field.supports(target, device), "{} is unavailable on this device.", field.label());
            if Setting::LOCATION.contains(&field) {
                ensure!(value.is_some(), "Addresses cannot be reset.");
                ensure!(
                    !plan.actions.iter().any(|a| a.id == id)
                        && !plan.links.iter().any(|link| link.linux == id || link.windows == id),
                    "Remove this device’s sync, addition or removal before editing its address."
                );
            }
            ensure!(
                !plan
                    .actions
                    .iter()
                    .any(|a| a.id == id && a.target == target && a.operation == Operation::Remove),
                "Discard the edits on {} before removing this pairing.",
                target.target()
            );
            ensure!(device.settings.values.get(&field) != value.as_ref(), "This setting is unchanged.");
            if let Some(v) = value {
                ensure!(field.normalize(v)? == *v, "Invalid setting format.");
            }
            groups.insert((id, target));
        }
        let mut destinations = BTreeSet::new();
        let mut windows_cache = BTreeSet::new();
        for (id, target) in groups {
            let device = self.editable(plan, id, target)?;
            let values = device.settings.edited(&plan.settings, id, target);
            let touched = |field| seen.contains(&(id, target, field));
            if touched(DeviceAddress) || touched(AddressType) {
                let to = plan.destination(id, target)?;
                let windows = target == Direction::ToWindows;
                ensure!(to.address != to.adapter, "The adapter and device addresses must differ.");
                if values.get(&AddressType).is_some_and(|v| v == "static") {
                    ensure!(
                        to.address.is_static() && to.address.number() != 0xc00000000000,
                        "Use a static random address starting with C, D, E or F."
                    );
                }
                let occupied =
                    |other: Id| other.address == to.address && (windows || other.adapter == to.adapter);
                ensure!(
                    !self.devices(target).any(|d| d.id != id && occupied(d.id))
                        && !plan.actions.iter().any(|a| a.target == target
                            && a.operation == Operation::Add
                            && occupied(a.id))
                        && !plan.links.iter().any(|l| l.moves_address()
                            && plan.target(*l) == target
                            && occupied(l.windows))
                        && destinations.insert((target, to))
                        && (!windows || windows_cache.insert(to.address)),
                    "{} already uses this address.",
                    target.target()
                );
            }
            if touched(LastBearer) && values.contains_key(&LastBearer) {
                ensure!(
                    values.get(&Bearer).is_some_and(|v| v == "last-used"),
                    "Choose Last used (bearer=last-used) to set the last connection."
                );
            }
            if Setting::TIMING.into_iter().any(touched)
                && Setting::TIMING.iter().any(|k| values.contains_key(k))
            {
                let mut timing = [0_u32; 4];
                for (slot, key) in timing.iter_mut().zip(Setting::TIMING) {
                    let value = values
                        .get(&key)
                        .context("Set all four connection values or reset the whole group.")?;
                    *slot = key.normalize(value)?.parse()?;
                }
                let [min, max, latency, timeout] = timing;
                ensure!(min <= max, "The minimum interval cannot exceed the maximum.");
                ensure!(
                    (latency + 1) * max < 4 * timeout,
                    "Increase the timeout or reduce the maximum interval or latency."
                );
            }
            if Setting::HARDWARE.into_iter().any(touched)
                && Setting::HARDWARE.iter().any(|k| values.contains_key(k))
            {
                ensure!(
                    values.contains_key(&IdSource) && values.contains_key(&Vendor),
                    "Set a source and vendor ID, or reset the device IDs."
                );
            }
        }
        Ok(())
    }
}
