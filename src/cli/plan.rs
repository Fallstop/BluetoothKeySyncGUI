use super::args::Change;
use crate::{
    Address, Device, DeviceAction,
    Direction::{self, ToLinux, ToWindows},
    Id, Link, Operation, Report, Selection, Setting,
    tasks::{Extras, PairRequest},
};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

pub(super) fn devices(report: &Report, side: Direction) -> impl Iterator<Item = &Device> {
    report.devices(side)
}

pub(super) fn resolve(report: &Report, selector: &str, side: Option<Direction>) -> Result<Id> {
    resolve_planned(report, selector, side, None)
}

fn resolve_planned(
    report: &Report,
    selector: &str,
    side: Option<Direction>,
    plan: Option<&Selection>,
) -> Result<Id> {
    let address = selector.parse::<Address>().ok();
    let full = selector
        .split_once('/')
        .and_then(|(a, b)| Some(Id { adapter: a.parse().ok()?, address: b.parse().ok()? }));
    let mut ids = BTreeSet::new();
    let name = selector.to_lowercase();
    for target in [ToLinux, ToWindows] {
        if side.is_some_and(|s| s != target) {
            continue;
        }
        let additions = report
            .additions
            .iter()
            .filter(move |(os, d)| *os == target && plan.is_some_and(|p| p.adding(d.id, *os)))
            .flat_map(|(os, device)| {
                std::iter::once(device).chain(report.device(device.id, os.reverse()).ok())
            });
        for device in devices(report, target).chain(additions) {
            let matched = if let Some(id) = full {
                id == device.id
            } else if let Some(address) = address {
                address == device.id.address
            } else {
                !name.is_empty()
                    && (device.name.to_lowercase() == name
                        || device.label().to_lowercase() == name
                        || [Setting::Alias, Setting::Name, Setting::FriendlyName, Setting::LeName]
                            .iter()
                            .any(|k| {
                                device.settings.values.get(k).is_some_and(|s| s.to_lowercase() == name)
                            }))
            };
            if matched {
                ids.insert(device.id);
            }
        }
    }
    ensure!(
        !ids.is_empty(),
        "No matching device on the requested system. Use list to check the address."
    );
    ensure!(ids.len() == 1, "More than one device matches. Use ADAPTER/MAC from list.");
    Ok(*ids.first().unwrap())
}

#[derive(Default, Clone)]
pub(super) struct Batch {
    pub plan: Selection,
    pub extras: Extras,
}

impl Batch {
    pub fn len(&self) -> usize {
        self.plan.len() + self.extras.len()
    }
    pub fn review(&self, report: &Report) -> Result<()> {
        self.extras.review(report, &self.plan)
    }

    pub fn stage(&mut self, report: &Report, changes: &[Change]) -> Result<()> {
        // A failed shell command leaves the preceding draft available.
        let mut draft = self.clone();
        // An explicit direction wins over a bulk selection. Resolve every
        // addition before editing it, independent of flag order.
        let mut bulk = None;
        for change in changes {
            match change {
                Change::Action(..) => draft.add(report, change)?,
                Change::All(direction) => {
                    ensure!(bulk.replace(*direction).is_none(), "Choose a single bulk direction.")
                }
                _ => {}
            }
        }
        for change in changes {
            if !matches!(change, Change::Action(..) | Change::All(..)) {
                draft.add(report, change)?;
            }
        }
        if let Some(direction) = bulk {
            draft.add(report, &Change::All(direction))?;
        }
        *self = draft;
        Ok(())
    }

    fn add(&mut self, report: &Report, change: &Change) -> Result<()> {
        use Change::*;
        let plan = &mut self.plan;
        match change {
            Sync(selector, target) => {
                let id = resolve(report, selector, None)?;
                let link = Link { windows: id, linux: id };
                ensure!(
                    !plan.links.contains(&link),
                    "This device is already queued. Drop its sync before changing direction."
                );
                let pair = report
                    .pairs
                    .iter()
                    .find(|p| p.link() == link)
                    .context("This device needs an addition or a confirmed match.")?;
                ensure!(
                    pair.can_sync(*target),
                    "{}",
                    pair.blocked.as_deref().unwrap_or("The pairing already matches.")
                );
                plan.select(link, *target)?;
            }
            All(target) => {
                let mut any = false;
                for pair in &report.pairs {
                    let link = pair.link();
                    if !plan.selectable(pair, *target) {
                        continue;
                    }
                    any = true;
                    if !plan.links.contains(&link) {
                        plan.select(link, *target)?;
                    }
                }
                ensure!(any, "No eligible exact matches need syncing.");
            }
            Action(selector, target, op) => {
                let side = if *op == Operation::Add { target.reverse() } else { *target };
                let id = resolve(report, selector, Some(side))?;
                plan.stage_action(report, DeviceAction { id, target: *target, operation: *op })?;
            }
            Match(w, l) => {
                let link = Link {
                    windows: resolve(report, w, Some(ToWindows))?,
                    linux: resolve(report, l, Some(ToLinux))?,
                };
                ensure!(
                    report.suggestions.iter().any(|p| p.link() == link && p.can_sync(ToLinux)),
                    "This is not a suggested match. Check both addresses in list."
                );
                plan.select(link, ToLinux)?;
            }
            Set(selector, target, field, value) => {
                let id = resolve_planned(report, selector, Some(*target), Some(plan))?;
                let device = report.editable(plan, id, *target)?;
                // Keys live with the pairing, not in the shared display cache.
                if let Some(reason) = device.settings.unavailable.as_ref().filter(|_| !field.is_key()) {
                    anyhow::bail!("{reason}");
                }
                ensure!(
                    !plan
                        .actions
                        .iter()
                        .any(|a| a.id == id && a.target == *target && a.operation == Operation::Remove),
                    "Cannot edit a pairing queued for removal."
                );
                plan.stage_setting(device, *target, *field, value.as_deref())?;
            }
            Pair(selector, address, manual_pin) => {
                let source = resolve(report, selector, Some(ToWindows))?;
                self.extras.pairings.push(PairRequest {
                    source,
                    address: *address,
                    name: None,
                    manual_pin: *manual_pin,
                });
            }
            Save(path) => {
                ensure!(self.extras.export.is_none(), "Choose a single output file.");
                self.extras.export = Some(path.clone());
            }
            Import(path) => {
                let restore = crate::configuration::Configuration::load(path)?.restore(report, plan)?;
                ensure!(
                    restore.plan.len() > plan.len(),
                    "Nothing to restore. {} unchanged, {} unavailable.",
                    restore.unchanged,
                    restore.skipped.len()
                );
                if !restore.skipped.is_empty() {
                    eprintln!(
                        "Skipped {} missing, incompatible or locked records.",
                        restore.skipped.len()
                    );
                }
                *plan = restore.plan;
            }
        }
        if plan.writes(ToWindows)
            && let Some(reason) = &report.read_only
        {
            anyhow::bail!("{reason}");
        }
        Ok(())
    }

    pub fn drop_at(&mut self, report: &Report, number: usize) -> Result<()> {
        ensure!((1..=self.len()).contains(&number), "Choose a row number from the queue.");
        let mut i = number - 1;
        if i < self.plan.links.len() {
            self.plan.unselect(self.plan.links[i]);
            return Ok(());
        }
        i -= self.plan.links.len();
        if i < self.plan.actions.len() {
            self.plan.drop_action(i);
            return Ok(());
        }
        i -= self.plan.actions.len();
        if i < self.plan.creations.len() {
            self.plan.creations.remove(i);
            return Ok(());
        }
        i -= self.plan.creations.len();
        if i < self.plan.settings.len() {
            // A shell user may still be typing a group one field at a time.
            // Preserve partial drafts and keep a complete queue valid.
            if report.validate_settings(&self.plan).is_ok() {
                self.plan.drop_setting(report, i);
            } else {
                self.plan.settings.remove(i);
            }
            return Ok(());
        }
        i -= self.plan.settings.len();
        if i < self.extras.pairings.len() {
            self.extras.pairings.remove(i);
        } else {
            self.extras.export = None;
        }
        Ok(())
    }
}
