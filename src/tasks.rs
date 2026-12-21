//! Operations requiring a live radio or a file chooser are executed by the
//! unprivileged client after a successful store transaction. They never run
//! inside the worker, the Bluetooth pause or the reversible backup.
use crate::{Address, Id, Report, Selection, Session, companion, radio};
use anyhow::{Result, ensure};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PairRequest {
    pub source: Id,
    pub address: Address,
    pub name: Option<String>,
    pub manual_pin: bool,
}

#[derive(Default, Clone, Debug)]
pub(crate) struct Extras {
    pub pairings: Vec<PairRequest>,
    pub export: Option<PathBuf>,
}

#[derive(Default, Debug, serde::Serialize)]
pub(crate) struct Outcome {
    pub receipt: Option<crate::Receipt>,
    pub paired: usize,
    pub exported: bool,
    pub errors: Vec<String>,
}

impl Extras {
    pub fn len(&self) -> usize {
        self.pairings.len() + usize::from(self.export.is_some())
    }
    pub(crate) fn check_addresses(&self, selection: &Selection) -> Result<()> {
        ensure!(
            !self.pairings.iter().any(|request| selection.moving(request.source)),
            "Remove the pairing request before editing its address."
        );
        Ok(())
    }

    /// No filesystem access. This also runs during desktop rendering.
    pub fn validate(&self, report: &Report, selection: &Selection) -> Result<()> {
        ensure!(self.len() > 0 || !selection.is_empty(), "Queue at least one change.");
        if !selection.is_empty() {
            report.review(selection)?;
        }
        self.check_addresses(selection)?;
        let mut ids = BTreeSet::new();
        let mut peers = BTreeSet::new();
        for request in &self.pairings {
            let id = request.source;
            ensure!(
                ids.insert(id) && peers.insert((id.adapter, request.address)),
                "A device can only be paired once per batch."
            );
            ensure!(
                report.windows_only.iter().any(|d| d.id == id),
                "The original pairing changed. Compare again."
            );
            ensure!(
                !selection.actions.iter().any(|a| a.id == id)
                    && !selection.links.iter().any(|l| l.windows == id),
                "Choose either a saved pairing or manual pairing for this device."
            );
        }
        Ok(())
    }

    pub fn review(&self, report: &Report, selection: &Selection) -> Result<()> {
        self.validate(report, selection)?;
        if let Some(path) = &self.export {
            companion::check_destination(path)?;
        }
        Ok(())
    }
    pub fn apply(
        &self,
        session: &mut Session,
        selection: Selection,
        prompt: impl Fn(radio::Prompt),
    ) -> Result<Outcome> {
        self.review(&session.report, &selection)?;
        let mut result = Outcome::default();
        if !selection.is_empty() {
            let linux = crate::Direction::ToLinux;
            let imports: Vec<_> = selection
                .actions
                .iter()
                .filter(|a| a.operation == crate::Operation::Add && a.target == linux)
                .map(|a| a.id)
                .chain(selection.creations.iter().filter(|c| c.target == linux).map(|c| c.id))
                .collect();
            let mut receipt = session.sync(selection)?;
            if !imports.is_empty() && !radio::loaded(&imports) {
                let warning = receipt.warning.get_or_insert_default();
                if !warning.is_empty() {
                    warning.push(' ');
                }
                warning.push_str("Records saved. BlueZ hasn’t confirmed all the new pairings. Check Bluetooth settings.");
            }
            result.receipt = Some(receipt);
        }
        if let Some(path) = &self.export {
            match companion::save_companion(path) {
                Ok(()) => result.exported = true,
                Err(e) => result.errors.push(e.to_string()),
            }
        }
        for request in &self.pairings {
            let Some(device) =
                session.report.windows_only.iter().find(|d| d.id == request.source).cloned()
            else {
                result.errors.push("Device list changed. Search again before pairing.".into());
                continue;
            };
            match radio::pair_selected(
                device.clone(),
                request.address,
                request.name.as_deref(),
                request.manual_pin,
                &prompt,
            ) {
                Ok(()) => result.paired += 1,
                Err(e) => result.errors.push(format!("{} · {e}", device.label())),
            }
        }
        if result.paired > 0
            && let Err(e) = session.refresh()
        {
            result.errors.push(e.to_string());
        }
        Ok(result)
    }
}
