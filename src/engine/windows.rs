//! Existing pairings use fixed-width updates. Explicit additions and
//! removals are staged separately against the selected control set.
mod identity;
mod keys;
mod manage;
mod preferences;
use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use zeroize::Zeroizing;

use super::{
    bond::{Bond, Inventory, Le, Secret},
    regf::{Hive, Key, Value},
};
use crate::{Address, Change, Id, Pair};

const NO_SET: &str = "Windows has no active control set. Choose its SYSTEM file after a full restart.";
const BAD_RECORD: &str = "Windows saved an incomplete pairing. Pair again in Windows.";
const CONFLICT: &str = "Windows has more than one record for this pairing. Pair again in Windows.";

#[derive(Default)]
pub(super) struct Windows {
    pub inventory: Inventory,
    slots: BTreeMap<Id, Slots>,
    control_set: u32,
    radios: BTreeMap<Address, Radio>,
    has_cache: bool,
    cache: BTreeMap<Address, Cached>,
}

#[derive(Default)]
struct Radio {
    port: bool,
    port_le: bool,
    legacy: bool,
}

#[derive(Default)]
struct Slots {
    classic: Option<usize>,
    le: Option<LeSlots>,
    identity: Option<usize>,
}

struct LeSlots {
    key: usize,
    ediv: usize,
    rand: usize,
}

pub(super) struct Patch {
    pub offset: usize,
    pub data: Zeroizing<Vec<u8>>,
}

impl Patch {
    fn new(offset: Option<usize>, data: &[u8]) -> Result<Self> {
        Ok(Self { offset: offset.context(BAD_RECORD)?, data: Zeroizing::new(data.to_vec()) })
    }
}

fn find<'a>(items: &'a [Value<'_>], name: &str) -> Option<&'a Value<'a>> {
    items.iter().find(|v| v.name.eq_ignore_ascii_case(name))
}

fn number(v: &Value<'_>) -> Result<u32> {
    ensure!(v.kind == 4, BAD_RECORD);
    Ok(u32::from_le_bytes(v.data.try_into()?))
}

fn binary(v: &Value<'_>) -> Result<Secret> {
    ensure!(v.kind == 3, BAD_RECORD);
    Secret::new(v.data.try_into()?)
}

fn display_name(v: &Value<'_>) -> Option<String> {
    if v.kind == 3 {
        let utf8 = v.data.strip_suffix(&[0]).unwrap_or(v.data);
        if !utf8.contains(&0)
            && let Ok(name) = std::str::from_utf8(utf8)
        {
            return Some(name.trim().to_owned());
        }
    }
    if matches!(v.kind, 1..=3 | 7) && v.data.len().is_multiple_of(2) {
        let units: Vec<_> = v
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|v| u16::from_le_bytes(*v))
            .take_while(|v| *v != 0)
            .collect();
        return String::from_utf16(&units).ok().map(|s| s.trim().to_owned());
    }
    None
}

struct Cached {
    settings: crate::Settings,
    name: String,
    random: Option<bool>,
    class: Option<u32>,
    appearance: Option<u16>,
}

fn device_cache(cache: Key<'_>) -> Result<BTreeMap<Address, Cached>> {
    let mut devices = BTreeMap::new();
    for item in cache.children()? {
        let Ok(address) = item.name()?.parse::<Address>() else { continue };
        let Ok(values) = item.values() else { continue };
        let name = ["Name", "FriendlyName", "LEName"]
            .into_iter()
            .filter_map(|k| find(&values, k).and_then(display_name))
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        let random = find(&values, "LEAddressType")
            .and_then(|v| number(v).ok())
            .filter(|v| *v < 2)
            .map(|v| v == 1);
        let class = find(&values, "COD").and_then(|v| number(v).ok()).filter(|v| *v <= 0xffffff);
        let appearance = find(&values, "LEAppearance").and_then(|v| number(v).ok()?.try_into().ok());
        devices.insert(
            address,
            Cached { name, random, class, appearance, settings: preferences::read(&values) },
        );
    }
    Ok(devices)
}

fn read_le(values: &[Value<'_>], bond: &mut Bond, slots: &mut Slots) -> Result<()> {
    if let Some(value) = find(values, "IRK") {
        if slots.identity.is_some() {
            bond.issue = Some(CONFLICT);
        } else if value.data != [0; 16] {
            slots.identity = Some(value.offset);
            bond.identity = Some(binary(value)?);
        }
    }
    let Some(key) = find(values, "LTK") else {
        if ["EDIV", "ERand", "KeyLength"].iter().any(|name| find(values, name).is_some()) {
            bond.issue = Some(BAD_RECORD);
        }
        return Ok(());
    };
    if slots.le.is_some() {
        bond.issue = Some(CONFLICT);
        return Ok(());
    }
    let ediv = find(values, "EDIV").context(BAD_RECORD)?;
    let rand = find(values, "ERand").context(BAD_RECORD)?;
    ensure!(matches!(rand.kind, 11 | 3), BAD_RECORD);
    let size = number(find(values, "KeyLength").context(BAD_RECORD)?)?.try_into()?;
    ensure!((7..=16).contains(&size), BAD_RECORD);
    let auth = find(values, "Authenticated").map(number).transpose()?;
    ensure!(auth.is_none_or(|v| v <= 1), BAD_RECORD);
    if let Some(value) = find(values, "AddressType") {
        let kind = number(value)?;
        ensure!(kind <= 1, BAD_RECORD);
        bond.random = Some(kind == 1);
    }
    bond.le = Some(Le {
        key: binary(key)?,
        size,
        auth: auth.map(|v| v as u8),
        ediv: number(ediv)?.try_into()?,
        rand: u64::from_le_bytes(rand.data.try_into()?),
    });
    slots.le = Some(LeSlots { key: key.offset, ediv: ediv.offset, rand: rand.offset });
    Ok(())
}

impl Windows {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let hive = Hive::parse(bytes)?;
        let select = hive.open("Select")?.context(NO_SET)?.values()?;
        let number = number(find(&select, "Current").context(NO_SET)?).context(NO_SET)?;
        ensure!((1..=999).contains(&number), NO_SET);
        let services = hive.open(&format!(r"ControlSet{number:03}\Services"))?.context(NO_SET)?;
        let mut windows = Windows { control_set: number, ..Default::default() };
        let mut cache = BTreeMap::new();
        for branch in ["BTHPORT", "BTHLE"] {
            let Some(service) = services.child(branch)? else { continue };
            let Some(parameters) = service.child("Parameters")? else { continue };
            if branch == "BTHPORT"
                && let Some(devices) = parameters.child("Devices")?
            {
                cache = device_cache(devices)?;
            }
            let Some(keys) = parameters.child("Keys")? else { continue };
            for controller in keys.children()? {
                let Ok(adapter) = controller.name()?.parse::<Address>() else { continue };
                windows.inventory.adapters.insert(adapter);
                let radio = windows.radios.entry(adapter).or_default();
                if branch == "BTHPORT" {
                    radio.port = true;
                    radio.port_le = !controller.children()?.is_empty();
                } else {
                    radio.legacy = true;
                }
                windows.controller(controller, adapter)?;
            }
        }
        windows.inventory.entries.retain(|_, bond| {
            if bond.classic.is_none() && bond.le.is_none() && bond.identity.is_some() {
                bond.issue = Some(BAD_RECORD);
            }
            bond.classic.is_some() || bond.le.is_some() || bond.issue.is_some()
        });
        let mut owners = BTreeMap::new();
        for id in windows.inventory.entries.keys() {
            *owners.entry(id.address).or_insert(0_usize) += 1;
        }
        let has_cache = hive.open(&windows.parameters("BTHPORT"))?.is_some();
        for (id, bond) in &mut windows.inventory.entries {
            if let Some(cached) = cache.get(&id.address) {
                bond.settings.clone_from(&cached.settings);
                bond.name.clone_from(&cached.name);
                bond.class = cached.class;
                bond.appearance = cached.appearance;
                if let (Some(key), Some(device)) = (bond.random, cached.random)
                    && key != device
                {
                    bond.issue = Some("Windows has conflicting LE address types. Check the pairing.");
                }
                bond.random = bond.random.or(cached.random);
            }
            if owners[&id.address] > 1 {
                bond.settings.unavailable =
                    Some("Windows shares this name across multiple adapters.".into());
            } else if !has_cache {
                bond.settings.unavailable =
                    Some("This Windows installation has no Bluetooth device cache.".into());
            }
            if bond.le.is_some() && bond.random == Some(true) && !id.address.is_static() {
                bond.issue = Some("Windows only has a temporary address. Pair again in Windows.");
            }
        }
        windows.has_cache = has_cache;
        windows.cache = cache;
        Ok(windows)
    }

    fn controller(&mut self, node: Key<'_>, adapter: Address) -> Result<()> {
        for item in node.values()? {
            let Ok(address) = item.name.parse::<Address>() else { continue };
            let id = Id { adapter, address };
            let bond = self.inventory.entries.entry(id).or_default();
            let slots = self.slots.entry(id).or_default();
            match binary(&item) {
                Ok(key) if slots.classic.is_none() => {
                    bond.keys.insert(crate::Setting::LinkKey, key.hex());
                    bond.classic = Some(key);
                    slots.classic = Some(item.offset);
                }
                Ok(_) => bond.issue = Some(CONFLICT),
                Err(_) => bond.issue = Some(BAD_RECORD),
            }
        }
        for child in node.children()? {
            let Ok(address) = child.name()?.parse::<Address>() else { continue };
            let id = Id { adapter, address };
            let bond = self.inventory.entries.entry(id).or_default();
            let slots = self.slots.entry(id).or_default();
            let read = child.values().and_then(|values| {
                keys::read(&values, &mut bond.keys, &mut bond.facts);
                read_le(&values, bond, slots)
            });
            if read.is_err() {
                bond.issue = Some(BAD_RECORD);
            }
        }
        ensure!(self.inventory.entries.len() <= 2048, "Too many Windows pairings to compare.");
        Ok(())
    }

    pub fn patches(&self, pair: &Pair, source: &Bond) -> Result<Vec<Patch>> {
        let slots = self.slots.get(&pair.windows.id).context(BAD_RECORD)?;
        let mut edits = Vec::new();
        for change in &pair.changes {
            match change {
                Change::Classic => edits
                    .push(Patch::new(slots.classic, &source.classic.as_ref().context(BAD_RECORD)?.0)?),
                Change::LowEnergy => {
                    let le = source.le.as_ref().context(BAD_RECORD)?;
                    let loc = slots.le.as_ref().context(BAD_RECORD)?;
                    edits.push(Patch::new(Some(loc.key), &le.key.0)?);
                    edits.push(Patch::new(Some(loc.ediv), &u32::from(le.ediv).to_le_bytes())?);
                    edits.push(Patch::new(Some(loc.rand), &le.rand.to_le_bytes())?);
                }
                Change::Identity => edits.push(Patch::new(
                    slots.identity,
                    &source.identity.as_ref().context(BAD_RECORD)?.0,
                )?),
                Change::Address => anyhow::bail!("Windows device addresses cannot be moved."),
            }
        }
        Ok(edits)
    }
}
