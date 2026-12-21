//! A queue is explicit. Changing the direction of a sync never redirects a
//! removal, a setting, an addition or a confirmed address change.
use crate::{DeviceAction, Direction, Link, Operation, Report, Selection};
use anyhow::{Result, ensure};

impl Selection {
    pub fn clear(&mut self) {
        self.links.clear();
        self.reversed.clear();
        self.settings.clear();
        self.actions.clear();
        self.creations.clear();
    }

    pub fn unselect(&mut self, link: Link) {
        self.links.retain(|l| *l != link);
        self.reversed.remove(&link);
    }

    pub fn select(&mut self, link: Link, target: Direction) -> Result<()> {
        ensure!(
            !self.moving(link.windows) && !self.moving(link.linux),
            "Finish the address edit before syncing this device."
        );
        ensure!(
            !link.moves_address() || target == Direction::ToLinux,
            "An address change can only update Linux."
        );
        ensure!(
            !self.actions.iter().any(|a| a.id == link.windows || a.id == link.linux),
            "Remove the queued addition or removal for this device first."
        );
        ensure!(
            !self
                .links
                .iter()
                .any(|l| *l != link && (link.windows == l.windows || link.linux == l.linux)),
            "This device already has a queued match."
        );
        if !self.links.contains(&link) {
            self.links.push(link);
        }
        if target == self.direction {
            self.reversed.remove(&link);
        } else {
            self.reversed.insert(link);
        }
        Ok(())
    }

    pub fn set_direction(&mut self, direction: Direction) {
        self.direction = direction;
        self.reversed = self
            .links
            .iter()
            .copied()
            .filter(|l| l.moves_address() && direction == Direction::ToWindows)
            .collect();
    }

    pub(crate) fn selectable(&self, pair: &crate::Pair, direction: Direction) -> bool {
        pair.can_sync(direction)
            && !self.moving(pair.windows.id)
            && !self.moving(pair.linux.id)
            && !self.actions.iter().any(|a| a.id == pair.windows.id || a.id == pair.linux.id)
    }

    pub fn select_all(&mut self, report: &Report) {
        for pair in &report.pairs {
            let link = pair.link();
            if self.selectable(pair, self.direction) && !self.links.contains(&link) {
                self.links.push(link);
            }
        }
    }

    pub fn adding(&self, id: crate::Id, target: Direction) -> bool {
        self.actions.contains(&DeviceAction { id, target, operation: Operation::Add })
    }

    /// Whether a sync, addition or removal already involves this device.
    pub(crate) fn touches(&self, id: crate::Id) -> bool {
        self.actions.iter().any(|a| a.id == id)
            || self.links.iter().any(|link| link.linux == id || link.windows == id)
    }

    pub fn drop_action(&mut self, index: usize) -> usize {
        let action = self.actions.remove(index);
        let before = self.settings.len();
        if action.operation == Operation::Add {
            self.settings.retain(|s| s.id != action.id || s.target != action.target);
        }
        before - self.settings.len()
    }

    pub fn stage_action(&mut self, report: &Report, action: DeviceAction) -> Result<()> {
        report.action_device(action)?;
        ensure!(!self.moving(action.id), "Finish the address edit first.");
        ensure!(!self.actions.contains(&action), "This action is already queued.");
        ensure!(
            !self.creations.iter().any(|c| c.id == action.id && c.target == action.target),
            "This pairing is already being created from a file."
        );
        if action.target == Direction::ToWindows
            && let Some(reason) = &report.read_only
        {
            anyhow::bail!("{reason}");
        }
        ensure!(
            !self.settings.iter().any(|s| s.id == action.id && s.target == action.target),
            "Discard the edits on {} before removing this pairing.",
            action.target.target()
        );
        ensure!(
            self.actions.iter().all(|a| a.id != action.id
                || (action.operation == Operation::Remove
                    && a.operation == Operation::Remove
                    && a.target != action.target)),
            "This pairing is already being added or removed."
        );
        ensure!(
            !self.links.iter().any(|l| l.windows == action.id || l.linux == action.id),
            "This device already has a queued sync."
        );
        self.actions.push(action);
        Ok(())
    }
}
