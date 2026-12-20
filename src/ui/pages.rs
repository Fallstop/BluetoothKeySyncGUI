use crate::{Direction, Operation, discovery::Source};
use gpui::{Context, Div, Pixels, div, prelude::*, px};

use super::{
    Action, Busy, Dashboard, Icon,
    controls::{column, heading, row, spacer, strong},
    motion::Bridge,
};

pub(super) fn count(n: usize, singular: &str) -> String {
    format!("{n} {singular}{}", if n == 1 { "" } else { "s" })
}

fn action_results(saved: usize, outcome: &crate::tasks::Outcome) -> Vec<String> {
    let mut lines = Vec::new();
    if saved > 0 && (outcome.paired > 0 || outcome.exported || !outcome.errors.is_empty()) {
        lines.push(format!("{} saved and verified.", count(saved, "change")));
    }
    if outcome.paired > 0 {
        lines.push(format!(
            "{} paired in Linux. Check the connection before syncing to Windows.",
            count(outcome.paired, "device")
        ));
    }
    if outcome.exported {
        lines.push("Windows app saved. Open it after booting Windows.".into());
    }
    lines
}

impl Dashboard {
    pub(super) fn drives(&self, height: Pixels, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let empty = self.drives.is_empty();
        let short = height < px(600.) && (self.drives.len() > 1 || self.info.is_some());
        let hint = if empty && self.info.is_none() {
            "No Windows drive found. Open it in your file manager, then refresh."
        } else {
            "You can also drop a Windows folder or SYSTEM file here."
        };
        let mut options = self
            .list("source-list")
            .child(heading("Choose your Windows drive").mb(px(6.)))
            .child(self.subtle(hint).mb(px(18.)));
        for (i, source) in self.drives.iter().enumerate() {
            let chosen = self.chosen == Some(i);
            let hint = match source {
                Source::Volume { encrypted: true, .. } => "Locked",
                _ if !source.supports_updates() || !self.allow_writes => "Read-only",
                Source::Hive(_) => "Windows",
                Source::Volume { .. } => "NTFS",
            };
            options = options.child(
                self.hit(("drive", i), source.title(), Action::Choose(i), cx)
                    .track_focus(&self.rows[i][0])
                    .flex_none()
                    .h(px(if short { 64. } else { 76. }))
                    .mb(px(8.))
                    .px(px(17.))
                    .gap(px(14.))
                    .border_color(if chosen { p.ink } else { p.line })
                    .rounded(px(13.))
                    .child(if source.locked() { Icon::Lock } else { Icon::Drive }.draw(24., p.ink))
                    .child(
                        column()
                            .min_w(px(0.))
                            .flex_1()
                            .gap(px(2.))
                            .child(strong(source.title()).truncate())
                            .child(self.data(source.location())),
                    )
                    .child(self.subtle(hint))
                    .child(
                        row()
                            .rounded_full()
                            .size(px(19.))
                            .border_1()
                            .justify_center()
                            .border_color(if chosen { p.ink } else { p.line })
                            .when(chosen, |el| el.child(div().size(px(11.)).bg(p.ink).rounded_full())),
                    ),
            );
        }
        let selected = self.chosen.and_then(|index| self.drives.get(index));
        let encrypted = selected.is_some_and(Source::locked);
        options = options.child(
            row()
                .gap(px(6.))
                .mt(px(3.))
                .when(!empty, |el| {
                    el.child(
                        self.text_button("Choose folder", Some(Icon::Folder), Action::Browse(true), cx)
                            .track_focus(&self.rows[self.drives.len()][0]),
                    )
                })
                .child(
                    self.text_button("Open SYSTEM file", Some(Icon::Drive), Action::Browse(false), cx)
                        .track_focus(&self.rows[self.drives.len()][1]),
                ),
        );
        // Keep the write preference visible even if the drive list scrolls.
        let writes = selected.is_some_and(Source::supports_updates).then(|| {
            let label = "Allow writes to this Windows drive";
            let enabled = self.allow_writes;
            self.hit("allow-writes", label, Action::AllowWrites, cx)
                .role(gpui::Role::CheckBox)
                .aria_toggled(if enabled { gpui::Toggled::True } else { gpui::Toggled::False })
                .flex_none()
                .mt(px(if short { 2. } else { 9. }))
                .px(px(10.))
                .h(px(48.))
                .gap(px(10.))
                .child(
                    row()
                        .size(px(18.))
                        .rounded(px(5.))
                        .border_1()
                        .justify_center()
                        .border_color(if enabled { p.ink } else { p.muted })
                        .when(enabled, |el| el.bg(p.ink).child(Icon::Check.draw(14., p.paper))),
                )
                .child(
                    column()
                        .child(strong(label).text_size(px(14.)))
                        .child(self.subtle("Opens read-only if Windows hasn’t fully shut down.")),
                )
        });
        let ready = match self.paired {
            _ if encrypted => {
                "Linux approval first, then your BitLocker password or recovery key.".to_owned()
            }
            Some(n) => format!("{} paired in Linux", count(n, "device")),
            None => "Linux pairings require administrator access".to_owned(),
        };
        column()
            .flex_1()
            .min_h(px(0.))
            .when(!short, |el| el.child(self.bridge(Bridge::Drives, Some(cx))))
            .child(div().h(px(if self.compact || self.info.is_some() { 6. } else { 35. })).flex_none())
            .child(options)
            .children(writes)
            .child(
                row()
                    .flex_none()
                    .py(px(if short { 7. } else { 14. }))
                    .gap(px(8.))
                    .child(Icon::Lock.draw(16., p.muted))
                    .child(self.subtle(ready)),
            )
            .child(self.bottom().child(spacer()).child(self.primary(
                if empty {
                    "Choose folder"
                } else if encrypted {
                    "Unlock & compare"
                } else {
                    "Compare devices"
                },
                if empty {
                    Icon::Folder
                } else if encrypted {
                    Icon::Lock
                } else {
                    Icon::Right
                },
                (selected.is_some() || empty).then_some(Action::Compare),
                cx,
            )))
    }

    pub(super) fn loading(&self, task: Busy) -> Div {
        let (title, note) = match task {
            Busy::Finding => ("Looking for Windows…", "Checking local drives"),
            Busy::Opening => ("Opening Windows…", "Your desktop may ask for administrator access."),
            Busy::Unlocking => {
                ("Unlocking the drive…", "Comparing pairings once Windows is available.")
            }
            Busy::Refreshing => ("Checking devices…", "Reading both systems"),
            Busy::Saving if !self.extras.pairings.is_empty() => {
                ("Applying changes…", "Keep the accessory nearby and approve the Linux pairing prompt.")
            }
            Busy::Saving if self.queue.is_empty() => {
                ("Saving the Windows app…", "Writing the selected file.")
            }
            Busy::Saving if self.managing() => {
                ("Saving changes…", "Backing up and checking each pairing")
            }
            Busy::Saving => ("Syncing devices…", "Saving a backup and verifying each change"),
            Busy::Restoring => ("Restoring pairings…", "Checking the previous backup"),
        };
        column()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .pb(px(65.))
            .child(self.bridge(Bridge::Progress, None))
            .child(heading(title))
            .child(self.subtle(note))
    }

    pub(super) fn complete(&self, cx: &Context<Self>) -> Div {
        let actions = &self.finished_actions;
        let removals = actions.iter().filter(|a| a.operation == Operation::Remove).count();
        let follow_ups = self.outcome.paired + usize::from(self.outcome.exported);
        let applied = self.finished_count + follow_ups;
        let title = if !self.outcome.errors.is_empty() {
            if applied > 0 {
                "Some changes need attention".into()
            } else {
                "Couldn’t finish the changes".into()
            }
        } else if follow_ups > 0 {
            format!("{} applied", count(applied, "change"))
        } else if self.restored {
            "Pairings restored".into()
        } else if self.finished_count == 1 && removals == 1 {
            format!("Removed from {}", actions[0].target.target())
        } else if self.finished_count == 1 && actions.len() == 1 {
            format!("{} pairing saved", actions[0].target.target())
        } else if !actions.is_empty() || self.finished_settings > 0 {
            format!("{} saved", count(self.finished_count, "change"))
        } else {
            format!("{} synced", count(self.finished_count, "device"))
        };
        let message = if self.finished_count == 0 {
            "Check the details below and try again."
        } else if self.restored {
            "The original pairings are back in place."
        } else if self.finished_settings == self.finished_count {
            "Your device settings have been saved."
        } else if removals == self.finished_count {
            "The selected pairings were removed. Undo restores the saved records."
        } else if actions
            .iter()
            .any(|a| a.target == Direction::ToWindows && a.operation == Operation::Add)
        {
            "Windows records saved. Restart into Windows to check the connection and driver setup."
        } else if !actions.is_empty() || self.finished_settings > 0 {
            "The selected changes are saved. Reconnect any devices you added."
        } else if self.finished_mixed {
            "Both systems are updated. Reconnect without pairing again."
        } else if self.finished_target == Direction::ToLinux {
            "Reconnect your devices in Linux without pairing again."
        } else {
            "Restart into Windows and reconnect your devices."
        };
        let mut body = self
            .list("done-list")
            .items_center()
            .child(spacer())
            .child(self.bridge(Bridge::Done, Some(cx)))
            .child(heading(title).mt(px(16.)));
        let mut lines = action_results(self.finished_count, &self.outcome);
        if lines.is_empty() {
            lines.push(message.into());
        }
        for line in lines {
            body = body.child(self.subtle(line).mt(px(8.)));
        }
        for error in &self.outcome.errors {
            body = body.child(strong(error.clone()).mt(px(10.)));
        }
        if let Some(receipt) = &self.receipt {
            body = body.child(self.data(format!("Backup   {}", receipt.backup)).mt(px(17.)));
            if let Some(warning) = &receipt.warning {
                body = body.child(strong(warning.clone()).mt(px(14.)));
            }
        }
        column().flex_1().min_h(px(0.)).child(body.child(spacer())).child(
            self.bottom()
                .when(self.report.undo.is_some() && self.receipt.is_some(), |el| {
                    el.child(self.text_button(
                        if actions.is_empty() && self.finished_settings == 0 {
                            "Undo sync"
                        } else {
                            "Undo changes"
                        },
                        Some(Icon::Undo),
                        Action::Undo,
                        cx,
                    ))
                })
                .child(spacer())
                .child(self.primary("Done", Icon::Check, Some(Action::Devices), cx)),
        )
    }

    pub(super) fn undo(&self, cx: &Context<Self>) -> Div {
        let Some(history) = &self.report.undo else { return column() };
        let linux = history.writes(Direction::ToLinux);
        let windows = history.writes(Direction::ToWindows);
        let side = if linux && windows {
            "both systems"
        } else if linux {
            "Linux"
        } else {
            "Windows"
        };
        let label = if history.actions.is_empty() && history.settings.is_empty() {
            format!("Restore {} on {side}?", count(history.devices.len(), "device"))
        } else {
            format!(
                "Undo {} on {side}?",
                count(history.devices.len() + history.actions.len() + history.settings.len(), "change")
            )
        };
        let message = if linux && windows {
            "Windows must be fully shut down. Bluetooth will disconnect briefly."
        } else if linux {
            "Bluetooth will disconnect briefly while the backup is restored."
        } else {
            "This writes the previous pairing values to your Windows registry."
        };
        let dense =
            self.compact || history.devices.len() + history.actions.len() + history.settings.len() >= 6;
        let header = self.review_heading(label, message.into(), dense);
        let mut content = self.list("undo-devices");
        for (device, label) in
            history.devices.iter().map(|(d, target)| (d, target.target().to_owned())).chain(
                history.actions.iter().map(|(d, action)| {
                    let verb =
                        if action.operation == Operation::Add { "Remove from" } else { "Restore on" };
                    (d, format!("{verb} {}", action.target.target()))
                }),
            )
        {
            content = content.child(
                row()
                    .py(px(14.))
                    .gap(px(16.))
                    .border_t_1()
                    .border_color(self.palette.line)
                    .flex_none()
                    .child(
                        Icon::for_device(device.icon.as_deref(), &device.name)
                            .draw(23., self.palette.ink),
                    )
                    .child(strong(device.label()).flex_1().min_w(px(0.)).truncate())
                    .child(self.subtle(label))
                    .child(self.data(device.id.address.to_string())),
            );
        }
        for (device, edit) in &history.settings {
            content = content.child(self.preference_row(device, edit, None, cx));
        }
        column().flex_1().min_h(px(0.)).child(header).child(content).child(
            self.bottom().child(self.text_button("Cancel", None, Action::Back, cx)).child(
                self.primary(
                    if history.actions.is_empty() && history.settings.is_empty() {
                        "Restore pairings"
                    } else {
                        "Undo changes"
                    },
                    Icon::Undo,
                    Some(Action::Restore),
                    cx,
                ),
            ),
        )
    }

    pub(super) fn guide(&self, cx: &Context<Self>) -> Div {
        let mut sections =
            self.list("guide").pt(px(18.)).child(heading("Keep the pairing that works").mb(px(14.)));
        let instructions = [
            (
                "Which direction?",
                "Keep the system where each accessory last worked. The big arrow changes the sync direction. A small arrow changes one row. Additions, matches, removals and settings keep their destination.",
            ),
            (
                "Where’s Windows?",
                "Restart Windows and choose Linux from the boot menu. Select the drive, drop its folder here or open Windows/System32/config/SYSTEM. For BitLocker, choose Unlock & compare and enter the drive password or recovery key.",
            ),
            (
                "Can I update Windows?",
                "Restart Windows directly into Linux. The app requests write access by default. Registry copies and drives that fail the shutdown check stay read-only.",
            ),
            (
                "Only on one system?",
                "Choose Add to Linux or Add to Windows to queue a copy. Open its settings to customize the new pairing, or click the checkmark to cancel.",
            ),
            (
                "Remove a pairing?",
                "Open device details and select Remove on one or both systems. Choose Keep to cancel a removal. Review changes shows the entire queue.",
            ),
            (
                "Edit device settings",
                "Open the chevron beside a device and choose Settings on either system. Changed values appear in review. Nothing is saved until you choose Apply changes.",
            ),
            (
                "Why do the addresses differ?",
                "Low Energy devices can change their address. We compare the addresses stored by Windows and Linux. Check both entries before accepting a match based on a name.",
            ),
            (
                "What changes?",
                "Review the queue before you apply it. Linux updates briefly disconnect Bluetooth. Undo can restore saved records while they still match. Live pairing and exported files are separate.",
            ),
            (
                "Keyboard",
                "Tab moves between controls. Enter or Space activates one. Ctrl+A toggles exact matches. Ctrl+R refreshes. Esc goes back.",
            ),
        ];
        for (title, detail) in instructions {
            sections = sections.child(
                column()
                    .flex_none()
                    .py(px(11.))
                    .gap(px(4.))
                    .child(strong(title))
                    .child(self.subtle(detail).text_size(px(14.)).line_height(px(21.))),
            );
        }
        column().min_h(px(0.)).flex_1().child(sections).child(
            self.bottom()
                .child(self.subtle(format!("Bluetooth Key Sync  {}", env!("CARGO_PKG_VERSION"))))
                .when(!cx.reduce_motion(), |el| {
                    el.child(self.text_button(
                        if self.motion_paused { "Resume motion" } else { "Pause motion" },
                        None,
                        Action::PauseMotion,
                        cx,
                    ))
                })
                .child(self.text_button("Close", Some(Icon::Close), Action::Help, cx)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::action_results;
    use crate::tasks::Outcome;

    #[test]
    fn mixed_results_include_every_success_even_when_another_action_failed() {
        let mut outcome = Outcome::default();
        assert!(action_results(2, &outcome).is_empty());
        outcome.exported = true;
        outcome.paired = 1;
        outcome.errors.push("Second device unavailable".into());
        let lines = action_results(2, &outcome);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("2 changes saved"));
        assert!(lines[1].starts_with("1 device paired"));
        assert!(lines[2].starts_with("Windows app saved"));
        outcome.paired = 0;
        outcome.exported = false;
        assert_eq!(action_results(1, &outcome), ["1 change saved and verified."]);
    }
}
