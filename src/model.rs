//! Metadata, user choices and saved pairing keys cross the desktop/worker
//! boundary. Unlock credentials and backup contents never do.
use std::{collections::BTreeSet, fmt, str::FromStr};

use crate::{Creation, Setting, SettingEdit, Settings};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// Bound and sanitize device names and labels before showing them on screen.
pub fn clean_name(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(96)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Address([u8; 6]);

impl Address {
    pub(crate) fn compact(self) -> String {
        self.to_string().replace(':', "").to_ascii_lowercase()
    }

    pub(crate) fn number(self) -> u64 {
        self.0.into_iter().fold(0, |n, b| (n << 8) | u64::from(b))
    }

    pub(crate) fn is_static(self) -> bool {
        self.0[0] & 0xc0 == 0xc0
    }

    pub fn suffix(self) -> String {
        format!("{:02X}:{:02X}:{:02X}", self.0[3], self.0[4], self.0[5])
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, byte) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(":")?;
            }
            write!(f, "{byte:02X}")?;
        }
        Ok(())
    }
}

impl FromStr for Address {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        let mut bytes = [0; 6];
        match text.as_bytes() {
            flat if flat.len() == 12 => {
                bytes = decode_hex(text).ok_or(())?;
            }
            [_, _, separator @ (b':' | b'-'), ..] if text.len() == 17 => {
                let mut parts = text.split(*separator as char);
                for b in &mut bytes {
                    *b = decode_hex::<1>(parts.next().ok_or(())?).ok_or(())?[0];
                }
            }
            _ => return Err(()),
        }
        if matches!(bytes, [0, 0, 0, 0, 0, 0] | [255, 255, 255, 255, 255, 255]) {
            return Err(());
        }
        Ok(Self(bytes))
    }
}

pub(crate) fn decode_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 || !text.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0; N];
    for (index, item) in out.iter_mut().enumerate() {
        *item = u8::from_str_radix(&text[2 * index..2 * index + 2], 16).ok()?;
    }
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Id {
    pub adapter: Address,
    pub address: Address,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Transport {
    Classic,
    LowEnergy,
    Dual,
    Unknown,
}

impl Transport {
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::LowEnergy => "Low Energy",
            Self::Dual => "Classic + LE",
            Self::Unknown => "Incomplete pairing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: Id,
    pub name: String,
    pub transport: Transport,
    pub icon: Option<String>,
    pub problem: Option<String>,
    /// A usable pairing can lack details required to create a new record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_issue: Option<String>,
    #[serde(default)]
    pub settings: Settings,
}

impl Device {
    pub fn label(&self) -> String {
        // Windows can save an empty friendly name. It is not a name to show.
        let named = |name: &&String| name.chars().any(|c| !c.is_whitespace() && !c.is_control());
        [Setting::Alias, Setting::FriendlyName]
            .iter()
            .filter_map(|field| self.settings.values.get(field))
            .chain([&self.name])
            .find(named)
            .cloned()
            .unwrap_or_else(|| self.id.address.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum Direction {
    #[default]
    ToLinux,
    ToWindows,
}

/// Unlike an update between two existing records, an add or removal has a
/// fixed destination. Never reverse one when the global arrow is clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Operation {
    Add,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DeviceAction {
    pub id: Id,
    pub target: Direction,
    pub operation: Operation,
}

impl DeviceAction {
    pub fn label(self) -> &'static str {
        match (self.operation, self.target) {
            (Operation::Add, Direction::ToLinux) => "Add to Linux",
            (Operation::Add, Direction::ToWindows) => "Add to Windows",
            (Operation::Remove, Direction::ToLinux) => "Remove from Linux",
            (Operation::Remove, Direction::ToWindows) => "Remove from Windows",
        }
    }
}

impl Direction {
    pub fn reverse(self) -> Self {
        match self {
            Self::ToLinux => Self::ToWindows,
            Self::ToWindows => Self::ToLinux,
        }
    }

    pub fn target(self) -> &'static str {
        match self {
            Self::ToLinux => "Linux",
            Self::ToWindows => "Windows",
        }
    }

    pub fn source(self) -> &'static str {
        self.reverse().target()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Link {
    pub windows: Id,
    pub linux: Id,
}

impl Link {
    pub fn moves_address(self) -> bool {
        self.windows.address != self.linux.address
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Classic,
    LowEnergy,
    Identity,
    Address,
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic pairing",
            Self::LowEnergy => "Low Energy pairing",
            Self::Identity => "LE identity",
            Self::Address => "Linux device address",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub windows: Device,
    pub linux: Device,
    pub changes: Vec<Change>,
    pub blocked: Option<String>,
    pub partial: bool,
    pub same_identity: bool,
}

impl Pair {
    pub fn link(&self) -> Link {
        Link { windows: self.windows.id, linux: self.linux.id }
    }

    pub fn label(&self) -> String {
        if self.linux.name.is_empty() { self.windows.label() } else { self.linux.label() }
    }

    pub fn can_sync(&self, direction: Direction) -> bool {
        self.blocked.is_none()
            && !self.changes.is_empty()
            && (direction == Direction::ToLinux || !self.link().moves_address())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub pairs: Vec<Pair>,
    pub windows_only: Vec<Device>,
    pub linux_only: Vec<Device>,
    pub suggestions: Vec<Pair>,
    /// Destination defaults, including any already cached name. Not counted
    /// as a saved device. Only available for eligible additions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additions: Vec<(Direction, Device)>,
    /// Adapters each system has pairings for. A new record needs one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub adapters: Vec<(Direction, Address)>,
    pub skipped: usize,
    pub read_only: Option<String>,
    pub undo: Option<Box<History>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub direction: Direction,
    pub links: Vec<Link>,
    /// The original journal format has a single direction for every link.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub reversed: BTreeSet<Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<DeviceAction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub creations: Vec<Creation>,
}

impl Selection {
    pub fn one_way(direction: Direction, links: Vec<Link>) -> Self {
        Self { direction, links, ..Self::default() }
    }

    pub fn target(&self, link: Link) -> Direction {
        if self.reversed.contains(&link) { self.direction.reverse() } else { self.direction }
    }

    pub fn writes(&self, direction: Direction) -> bool {
        self.settings.iter().any(|edit| edit.target == direction)
            || self.creations.iter().any(|creation| creation.target == direction)
            || self.actions.iter().any(|action| action.target == direction)
            || self.links.iter().any(|link| self.target(*link) == direction)
    }

    pub fn mixed(&self) -> bool {
        self.writes(Direction::ToLinux) && self.writes(Direction::ToWindows)
    }
}

impl Report {
    pub fn action_device(&self, action: DeviceAction) -> Result<&Device> {
        let source = match action.operation {
            Operation::Add => action.target.reverse(),
            Operation::Remove => action.target,
        };
        let single = match source {
            Direction::ToLinux => &self.linux_only,
            Direction::ToWindows => &self.windows_only,
        };
        let device = single
            .iter()
            .find(|d| d.id == action.id)
            .or_else(|| {
                if action.operation == Operation::Add {
                    return None;
                }
                self.pairs
                    .iter()
                    .map(|pair| match source {
                        Direction::ToLinux => &pair.linux,
                        Direction::ToWindows => &pair.windows,
                    })
                    .find(|d| d.id == action.id)
            })
            .ok_or_else(|| anyhow::anyhow!("The selected device changed. Compare again."))?;
        if action.operation == Operation::Add
            && let Some(reason) = device.problem.as_ref().or(device.import_issue.as_ref())
        {
            anyhow::bail!("{reason}");
        }
        Ok(device)
    }

    pub fn review(&self, selection: &Selection) -> Result<Vec<&Pair>> {
        ensure!(
            selection.reversed.iter().all(|link| selection.links.contains(link)),
            "Only selected devices can change direction."
        );
        if selection.writes(Direction::ToWindows)
            && let Some(reason) = &self.read_only
        {
            anyhow::bail!("{reason}");
        }
        ensure!(!selection.is_empty(), "Select at least one device.");
        self.validate_settings(selection)?;
        self.validate_creations(selection)?;
        let mut windows = BTreeSet::new();
        let mut linux = BTreeSet::new();
        for creation in &selection.creations {
            let side = if creation.target == Direction::ToLinux { &mut linux } else { &mut windows };
            side.insert(creation.id);
        }
        for &action in &selection.actions {
            self.action_device(action)?;
            let id = action.id;
            let unique = match (action.operation, action.target) {
                (Operation::Add, _) => windows.insert(id) && linux.insert(id),
                (Operation::Remove, Direction::ToLinux) => linux.insert(id),
                (Operation::Remove, Direction::ToWindows) => windows.insert(id),
            };
            ensure!(unique, "A device cannot be added, removed or synced twice.");
        }
        selection
            .links
            .iter()
            .map(|link| {
                ensure!(
                    windows.insert(link.windows) && linux.insert(link.linux),
                    "A device can only be selected once."
                );
                self.pairs
                    .iter()
                    .chain(&self.suggestions)
                    .find(|pair| pair.link() == *link && pair.can_sync(selection.target(*link)))
                    .ok_or_else(|| {
                        anyhow::anyhow!("The selected pairing is unavailable. Compare again.")
                    })
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct History {
    pub devices: Vec<(Device, Direction)>,
    pub actions: Vec<(Device, DeviceAction)>,
    #[serde(default)]
    pub settings: Vec<(Device, SettingEdit)>,
    /// Pairings the batch created from a file. Undo removes them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub creations: Vec<(Device, Direction)>,
}

impl History {
    pub fn writes(&self, direction: Direction) -> bool {
        self.settings.iter().any(|(_, edit)| edit.target == direction)
            || self.creations.iter().any(|(_, target)| *target == direction)
            || self.devices.iter().any(|(_, target)| *target == direction)
            || self.actions.iter().any(|(_, action)| action.target == direction)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub backup: String,
    pub warning: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_addresses() {
        for s in ["ABCDef012345", "ab:cd:EF:01:23:45", "ab-cd-ef-01-23-45"] {
            assert_eq!(s.parse::<Address>().unwrap().to_string(), "AB:CD:EF:01:23:45");
        }
        for s in [
            "000000000000",
            "FFFFFFFFFFFF",
            "../abcdefghi",
            "ab:cd-ef:01:23:45",
            "ab_cd_ef_01_23_45",
            "àààààà",
            "ab:cd:ef:01:23:4z",
        ] {
            assert!(s.parse::<Address>().is_err());
        }
    }
}
