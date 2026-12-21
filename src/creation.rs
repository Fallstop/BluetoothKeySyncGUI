//! A pairing rebuilt from saved values instead of the other system's record.
//! The worker treats every field as untrusted input and builds the record
//! with the same writers as an ordinary addition.
use std::{collections::BTreeSet, fmt};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    Device, Direction, Id, Redacted, Report, Selection, Setting, Setting::*, Settings, Transport,
    Values, check_groups, clean_name,
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Creation {
    pub id: Id,
    pub target: Direction,
    /// Pairing keys and preferences. A missing preference keeps its default.
    pub values: Values,
    /// Preferences and optional keys to leave unset where the system would
    /// write a default.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resets: Vec<Setting>,
}

impl fmt::Debug for Creation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Creation")
            .field("id", &self.id)
            .field("target", &self.target)
            .field("values", &Redacted(&self.values))
            .field("resets", &self.resets)
            .finish()
    }
}

// Each long-term key and the numbers stored beside it.
const FAMILIES: [[Setting; 5]; 2] = [
    [LongTermKey, KeySize, Ediv, Rand, LeSecurity],
    [PeripheralKey, PeripheralKeySize, PeripheralEdiv, PeripheralRand, PeripheralSecurity],
];

impl Creation {
    fn low_energy(&self) -> bool {
        self.values.contains_key(&LongTermKey) || self.values.contains_key(&PeripheralKey)
    }

    /// How the new record will look, for review and for the undo history.
    pub fn device(&self) -> Device {
        let transport = match (self.values.contains_key(&LinkKey), self.low_energy()) {
            (true, true) => Transport::Dual,
            (true, false) => Transport::Classic,
            (false, true) => Transport::LowEnergy,
            (false, false) => Transport::Unknown,
        };
        let name = [Name, LeName].iter().find_map(|k| self.values.get(k)).cloned();
        let mut values = self.values.clone();
        values.insert(DeviceAddress, self.id.address.to_string());
        Device {
            id: self.id,
            name: clean_name(&name.unwrap_or_default()),
            transport,
            icon: values.get(&Icon).cloned(),
            problem: None,
            import_issue: None,
            settings: Settings { values, ..Settings::default() },
        }
    }

    /// Complete a short hand-written record the way a fresh pairing would be
    /// saved. An explicit value always wins.
    pub(crate) fn with_defaults(mut self) -> Self {
        let linux = self.target == Direction::ToLinux;
        if self.values.contains_key(&LinkKey) && linux {
            for (field, value) in [(LinkKeyType, "4"), (PinLength, "0")] {
                self.values.entry(field).or_insert_with(|| value.into());
            }
        }
        for [key, size, ediv, rand, security] in FAMILIES {
            if !self.values.contains_key(&key) {
                continue;
            }
            for (field, value) in [(size, "16"), (ediv, "0"), (rand, "0")] {
                self.values.entry(field).or_insert_with(|| value.into());
            }
            let fixed = |field, value| self.values.get(&field).is_some_and(|v| v == value);
            let secure = fixed(size, "16") && fixed(ediv, "0") && fixed(rand, "0");
            if security.stored_on(linux) {
                self.values.entry(security).or_insert_with(|| if secure { "2" } else { "0" }.into());
            }
        }
        self
    }

    pub(crate) fn check(&self) -> Result<()> {
        let id = self.id;
        let linux = self.target == Direction::ToLinux;
        let has = |field| self.values.contains_key(&field);
        ensure!(id.address != id.adapter, "The adapter and device addresses must differ.");
        ensure!(
            has(LinkKey) || self.low_energy(),
            "A new pairing needs a link key or a long-term key."
        );
        let device = self.device();
        for (&field, value) in &self.values {
            ensure!(
                field != DeviceAddress && field.supports(self.target, &device),
                "{} cannot be set on a new {} pairing.",
                field.label(),
                self.target.target()
            );
            let normal =
                field.normalize(value).with_context(|| format!("Invalid {}.", field.label()))?;
            ensure!(normal == *value, "Invalid {}.", field.label());
        }
        let mut resets = BTreeSet::new();
        for &field in &self.resets {
            ensure!(
                resets.insert(field)
                    && !has(field)
                    && (!field.is_key() || field.optional_key())
                    && !Setting::LOCATION.contains(&field)
                    && field.supports(self.target, &device),
                "{} cannot be reset on a new {} pairing.",
                field.label(),
                self.target.target()
            );
        }
        let mut groups = vec![(LinkKey, &[LinkKeyType, PinLength][..])];
        groups.extend(FAMILIES.iter().map(|family| (family[0], &family[1..])));
        for (key, parts) in groups {
            for &part in parts.iter().filter(|part| has(key) && part.stored_on(linux)) {
                ensure!(has(part), "{} needs {}.", key.label(), part.label().to_lowercase());
            }
        }
        if self.low_energy() {
            let kind = self.values.get(&AddressType).context("Set the LE address type.")?;
            ensure!(
                kind != "static" || (id.address.is_static() && id.address.number() != 0xc00000000000),
                "Use a static random address starting with C, D, E or F."
            );
        }
        check_groups(&self.values, |_| true)
    }
}

impl Report {
    pub(crate) fn validate_creations(&self, plan: &Selection) -> Result<()> {
        let mut seen = BTreeSet::new();
        for creation in &plan.creations {
            let (id, target) = (creation.id, creation.target);
            ensure!(seen.insert((target, id)), "A pairing can only be created once.");
            ensure!(self.device(id, target).is_err(), "{} already has this pairing.", target.target());
            ensure!(
                self.adapters.contains(&(target, id.adapter)),
                "{} has no Bluetooth adapter {}.",
                target.target(),
                id.adapter
            );
            creation.check()?;
        }
        Ok(())
    }
}
