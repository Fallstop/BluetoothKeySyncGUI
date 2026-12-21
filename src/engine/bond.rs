use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{Change, Device, Id, Pair, Report, Transport, clean_name, decode_hex};

// Deliberately no Debug, Display, or Serialize on the pairing material.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub(super) struct Secret(pub [u8; 16]);

impl Secret {
    pub fn new(bytes: [u8; 16]) -> Result<Self> {
        ensure!(bytes != [0; 16] && bytes != [255; 16], "Empty pairing value");
        Ok(Self(bytes))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let bytes = decode_hex(text.strip_prefix("0x").unwrap_or(text))
            .ok_or_else(|| anyhow::anyhow!("Invalid Bluetooth key length or encoding"))?;
        Self::new(bytes)
    }

    pub fn same_identity(&self, other: &Self) -> bool {
        self == other || self.0.iter().rev().eq(other.0.iter())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Le {
    pub key: Secret,
    pub ediv: u16,
    pub rand: u64,
    pub size: u8,
    pub auth: Option<u8>,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Bond {
    pub settings: crate::Settings,
    pub name: String,
    pub icon: Option<String>,
    pub class: Option<u32>,
    pub appearance: Option<u16>,
    pub peripheral_only: bool,
    pub classic: Option<Secret>,
    pub le: Option<Le>,
    pub identity: Option<Secret>,
    pub random: Option<bool>,
    pub issue: Option<&'static str>,
}

impl Bond {
    pub fn shares_identity(&self, other: &Self) -> bool {
        matches!((&self.identity, &other.identity), (Some(a), Some(b)) if a.same_identity(b))
    }

    pub fn device(&self, id: Id) -> Device {
        let transport = match (self.classic.is_some(), self.le.is_some()) {
            (true, true) => Transport::Dual,
            (true, false) => Transport::Classic,
            (false, true) => Transport::LowEnergy,
            (false, false) => Transport::Unknown,
        };
        let mut settings = self.settings.clone();
        settings.values.insert(crate::Setting::DeviceAddress, id.address.to_string());
        if self.le.is_some()
            && let Some(random) = self.random
        {
            settings
                .values
                .insert(crate::Setting::AddressType, if random { "static" } else { "public" }.into());
        }
        if let Some(le) = &self.le {
            settings.facts.push((
                "LE role".into(),
                if self.peripheral_only { "Peripheral" } else { "Central" }.into(),
            ));
            settings.facts.push(("LE key size".into(), format!("{} bytes", le.size)));
            if let Some(kind) = le.auth {
                settings.facts.push((
                    "LE authentication".into(),
                    if kind & 1 == 1 { "Authenticated" } else { "Unauthenticated" }.into(),
                ));
            }
        }
        if self.identity.is_some() {
            settings.facts.push(("LE identity".into(), "Saved".into()));
        }
        Device {
            id,
            settings,
            name: clean_name(&self.name),
            icon: self.icon.as_deref().map(clean_name),
            transport,
            problem: self.issue.map(str::to_owned),
            import_issue: None,
        }
    }
}

#[derive(Default)]
pub(super) struct Inventory {
    pub entries: BTreeMap<Id, Bond>,
    pub adapters: BTreeSet<crate::Address>,
    pub revisions: BTreeMap<Id, [u8; 32]>,
    pub skipped: usize,
}

pub(super) fn compare(w: &Bond, l: &Bond, wid: Id, lid: Id) -> Pair {
    let mut changes = Vec::new();
    let mut blocked = w.issue.or(l.issue);
    let mut shared = false;
    if let (Some(a), Some(b)) = (&w.classic, &l.classic) {
        shared = true;
        if a != b {
            changes.push(Change::Classic);
        }
    }
    if let (Some(a), Some(b)) = (&w.le, &l.le) {
        shared = true;
        if l.peripheral_only && b.auth.is_some_and(|kind| kind < 2) {
            blocked = Some("This legacy Low Energy pairing belongs to the peripheral role only.");
        }
        if a.size != b.size
            || matches!((a.auth, b.auth), (Some(x), Some(y)) if x % 2 != y % 2)
            || (b.auth.is_some_and(|kind| kind > 1) && (a.ediv != 0 || a.rand != 0))
        {
            blocked = Some("The pairing security settings differ. Pair again on both systems.");
        }
        if let (Some(x), Some(y)) = (w.random, l.random)
            && x != y
        {
            blocked = Some("The address types differ. Check which Bluetooth channel you used.");
        }
        if a.key != b.key || a.ediv != b.ediv || a.rand != b.rand {
            changes.push(Change::LowEnergy);
        }
        if let (Some(x), Some(y)) = (&w.identity, &l.identity)
            && !x.same_identity(y)
        {
            changes.push(Change::Identity);
        }
    }
    if wid.address != lid.address {
        changes.push(Change::Address);
    }
    if !shared && blocked.is_none() {
        blocked = Some("No shared pairing type. Pair in both systems using the same Bluetooth mode.");
    }
    Pair {
        windows: w.device(wid),
        linux: l.device(lid),
        partial: w.le.is_some() != l.le.is_some()
            || w.classic.is_some() != l.classic.is_some()
            || w.identity.is_some() != l.identity.is_some(),
        changes,
        same_identity: w.shares_identity(l),
        blocked: blocked.map(str::to_owned),
    }
}

// Only propose a changed, static LE identity under the same adapter. A name
// match is a hint for the user, never an automatic assignment.
fn plausible(wid: Id, w: &Bond, lid: Id, l: &Bond) -> bool {
    if wid.adapter != lid.adapter
        || w.le.is_none()
        || l.le.is_none()
        || w.classic.is_some()
        || l.classic.is_some()
        || w.random == Some(false)
        || l.random != Some(true)
        || !wid.address.is_static()
        || !lid.address.is_static()
    {
        return false;
    }
    w.shares_identity(l)
        || (!w.name.trim().is_empty() && w.name.trim().eq_ignore_ascii_case(l.name.trim()))
}

pub(super) fn report(windows: &Inventory, linux: &Inventory) -> Report {
    let mut result = Report { skipped: windows.skipped + linux.skipped, ..Report::default() };
    for (&id, w) in &windows.entries {
        if let Some(l) = linux.entries.get(&id) {
            result.pairs.push(compare(w, l, id, id));
        } else {
            result.windows_only.push(w.device(id));
        }
    }
    let mut matched = BTreeSet::new();
    let mut by_name = Vec::new();
    for (&id, l) in &linux.entries {
        if windows.entries.contains_key(&id) {
            continue;
        }
        result.linux_only.push(l.device(id));
        for candidate in &result.windows_only {
            let wid = candidate.id;
            let w = &windows.entries[&wid];
            if plausible(wid, w, id, l) {
                let pair = compare(w, l, wid, id);
                if pair.blocked.is_some() {
                    continue;
                }
                if pair.same_identity {
                    matched.extend([id, wid]);
                    if result.suggestions.len() == 256 {
                        continue;
                    }
                    result.suggestions.push(pair);
                } else if by_name.len() < 256 {
                    by_name.push(pair);
                }
            }
        }
    }
    // Omit weaker alternatives for a device we can already identify.
    result.suggestions.extend(
        by_name
            .into_iter()
            .filter(|p| !matched.contains(&p.windows.id) && !matched.contains(&p.linux.id))
            .take(256 - result.suggestions.len()),
    );
    result
        .pairs
        .sort_by_cached_key(|p| (p.blocked.is_some(), p.changes.is_empty(), p.label().to_lowercase()));
    result.windows_only.sort_by_cached_key(|d| d.label().to_lowercase());
    result.linux_only.sort_by_cached_key(|d| d.label().to_lowercase());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(address: &str, identity: u8) -> (Id, Bond) {
        let id =
            Id { adapter: "02:10:20:30:40:50".parse().unwrap(), address: address.parse().unwrap() };
        let bond = Bond {
            name: "Travel Mouse".into(),
            identity: Some(Secret([identity; 16])),
            le: Some(Le { key: Secret([9; 16]), ediv: 0, rand: 0, auth: None, size: 16 }),
            random: Some(true),
            ..Default::default()
        };
        (id, bond)
    }

    #[test]
    fn identity_suppresses_a_weaker_same_name_suggestion_on_either_side() {
        let (w1, first) = sample("C1:20:30:40:50:61", 1);
        let (w2, second) = sample("C1:20:30:40:50:62", 2);
        let (l1, third) = sample("C1:20:30:40:50:63", 1);
        let (l2, fourth) = sample("C1:20:30:40:50:64", 4);
        let mut windows = Inventory::default();
        windows.entries.extend([(w1, first), (w2, second)]);
        let mut linux = Inventory::default();
        linux.entries.extend([(l1, third), (l2, fourth)]);
        let result = report(&windows, &linux);
        assert!(result.pairs.is_empty());
        assert_eq!(result.suggestions.len(), 2);
        let [a, b] = &result.suggestions[..] else { unreachable!() };
        assert!(a.same_identity && !b.same_identity);
        assert_eq!((a.windows.id, a.linux.id), (w1, l1));
        assert_eq!((b.windows.id, b.linux.id), (w2, l2));
    }

    #[test]
    fn never_suggest_temporary_public_or_cross_adapter_addresses() {
        let (wid, windows) = sample("C1:20:30:40:50:61", 1);
        let (mut lid, mut linux) = sample("C1:20:30:40:50:62", 1);
        linux.random = Some(false);
        assert!(!plausible(wid, &windows, lid, &linux));
        linux.random = Some(true);
        lid.adapter = "02:10:20:30:40:51".parse().unwrap();
        assert!(!plausible(wid, &windows, lid, &linux));
        lid.adapter = wid.adapter;
        lid.address = "41:20:30:40:50:61".parse().unwrap();
        assert!(!plausible(wid, &windows, lid, &linux));
    }
}
