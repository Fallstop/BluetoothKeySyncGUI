use crate::{Direction, Operation};
use gpui::{Animation, AnimationExt, Context, Div, Transformation, percentage, prelude::*, px};
use std::time::Duration;

use super::{
    Action, Busy, Dashboard, Icon,
    controls::{column, heading, row, spacer, strong},
    theme::Theme,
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
        lines.push("Windows app saved. Run it in Windows.".into());
    }
    lines
}

impl Dashboard {
    pub(super) fn loading(&self, task: Busy) -> Div {
        let title = match task {
            Busy::Finding => "Looking for Windows…",
            Busy::Opening => "Opening Windows…",
            Busy::Unlocking => "Unlocking drive…",
            Busy::Refreshing => "Checking devices…",
            Busy::Saving if !self.extras.pairings.is_empty() => "Applying changes…",
            Busy::Saving if self.queue.is_empty() => "Saving Windows app…",
            Busy::Saving if self.managing() => "Saving changes…",
            Busy::Saving => "Syncing devices…",
            Busy::Restoring => "Restoring pairings…",
        };
        let spinner = Icon::Refresh.draw(38., self.palette.accent);
        let spinner = if self.motion.active {
            spinner
                .with_animation(
                    "working",
                    Animation::new(Duration::from_millis(1100)).repeat().with_max_fps(30.),
                    |icon, t| icon.with_transformation(Transformation::rotate(percentage(t))),
                )
                .into_any_element()
        } else {
            spinner.into_any_element()
        };
        column()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .pb(px(65.))
            .child(spinner)
            .child(heading(title))
    }

    pub(super) fn complete(&self, cx: &Context<Self>) -> Div {
        let actions = &self.finished_actions;
        let saved = self.finished.total();
        let removals = actions.iter().filter(|a| a.operation == Operation::Remove).count();
        let follow_ups = self.outcome.paired + usize::from(self.outcome.exported);
        let applied = saved + follow_ups;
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
        } else if saved == 1 && removals == 1 {
            format!("Removed from {}", actions[0].target.target())
        } else if saved == 1 && actions.len() == 1 {
            format!("{} pairing saved", actions[0].target.target())
        } else if !actions.is_empty() || self.finished_settings > 0 {
            format!("{} saved", count(saved, "change"))
        } else {
            format!("{} synced", count(saved, "device"))
        };
        let message =
            if saved == 0 || self.restored || self.finished_settings == saved || removals == saved {
                None
            } else if actions
                .iter()
                .any(|a| a.target == Direction::ToWindows && a.operation == Operation::Add)
            {
                Some("Restart in Windows to finish driver setup.")
            } else if !actions.is_empty() || self.finished_settings > 0 {
                Some("Reconnect any devices you added.")
            } else if self.finished.mixed() {
                Some("Reconnect without pairing again.")
            } else if self.finished.linux > 0 {
                Some("Reconnect in Linux without pairing again.")
            } else {
                Some("Restart in Windows and reconnect.")
            };
        let p = self.palette;
        let attention = self.motion.signal == super::motion::Signal::Warning;
        let color = if attention { p.warn } else { p.ok };
        let stamp = row()
            .size(px(if self.compact { 56. } else { 80. }))
            .flex_none()
            .justify_center()
            .rounded(px(20.))
            .bg(color.opacity(0.10))
            .border_1()
            .border_color(color.opacity(0.26))
            .child(
                self.result_mark(
                    if attention { Icon::Warning } else { Icon::CircleCheck }
                        .draw(if self.compact { 34. } else { 48. }, color),
                ),
            );
        let mut body = self
            .list("done-list")
            .items_center()
            .text_center()
            .py(px(8.))
            .child(spacer())
            .child(stamp)
            .child(heading(title).mt(px(if self.compact { 10. } else { 18. })))
            .when(self.finished.mixed(), |el| {
                el.child(
                    row()
                        .gap(px(19.))
                        .mt(px(12.))
                        .flex_none()
                        .child(self.destination(Direction::ToWindows, None))
                        .child(strong(self.finished.windows.to_string()))
                        .child(self.destination(Direction::ToLinux, None))
                        .child(strong(self.finished.linux.to_string())),
                )
            });
        let mut lines = action_results(saved, &self.outcome);
        if lines.is_empty()
            && let Some(message) = message
        {
            lines.push(message.into());
        }
        for line in lines {
            body = body.child(self.subtle(line).text_size(px(14.)).mt(px(10.)));
        }
        for error in &self.outcome.errors {
            body = body.child(strong(error.clone()).text_color(p.danger).mt(px(10.)));
        }
        if let Some(receipt) = &self.receipt {
            let path = receipt.backup.clone();
            body = body.child(
                self.text_button("Copy backup path", Some(Icon::Copy), Action::CopyBackup, cx)
                    .mt(px(16.))
                    .tooltip(move |_, cx| cx.new(|_| super::controls::Tip(path.clone().into())).into()),
            );
            if let Some(warning) = &receipt.warning {
                body = body.child(strong(warning.clone()).text_color(p.warn).mt(px(14.)));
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
                .when(self.bluetooth.is_some() && self.motion.targets.linux > 0, |el| {
                    el.child(self.text_button(
                        if self.compact { "Bluetooth" } else { "Bluetooth settings" },
                        Some(Icon::External),
                        Action::BluetoothSettings,
                        cx,
                    ))
                })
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
        for (device, target, undo) in history
            .devices
            .iter()
            .map(|(d, target)| (d, *target, None))
            .chain(history.actions.iter().map(|(d, a)| (d, a.target, Some(a.operation))))
        {
            let operation = match undo {
                Some(Operation::Add) => "Remove added pairing",
                Some(Operation::Remove) => "Restore removed pairing",
                None => "Restore pairing",
            };
            content = content.child(
                row()
                    .py(px(if dense { 9. } else { 14. }))
                    .gap(px(14.))
                    .border_t_1()
                    .border_color(self.palette.line)
                    .flex_none()
                    .child(self.art.hardware(
                        Icon::for_device(device.icon.as_deref(), &device.name),
                        if dense { 34. } else { 42. },
                        self.palette.accent,
                    ))
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .child(strong(device.label()).truncate())
                            .child(self.data(device.id.address.to_string())),
                    )
                    .child(self.subtle(operation).text_color(if undo == Some(Operation::Add) {
                        self.palette.danger
                    } else {
                        self.palette.muted
                    }))
                    .child(self.destination(target, None)),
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
        let p = self.palette;
        let mut themes = row().bg(p.hover).rounded(px(11.)).p(px(3.));
        for (theme, label, icon) in [
            (Theme::System, "System", Icon::System),
            (Theme::Light, "Light", Icon::Sun),
            (Theme::Dark, "Dark", Icon::Moon),
        ] {
            let active = Theme::current(cx) == theme;
            themes = themes.child(
                self.button(("theme", theme as usize), label, Action::SetTheme(theme), cx)
                    .role(gpui::Role::RadioButton)
                    .aria_toggled(if active { gpui::Toggled::True } else { gpui::Toggled::False })
                    .gap(px(6.))
                    .px(px(11.))
                    .h(px(31.))
                    .rounded(px(8.))
                    .when(active, |el| el.bg(p.tile).text_color(p.accent))
                    .when(!active, |el| el.hover(move |s| s.bg(p.line)))
                    .child(icon.draw(16., if active { p.accent } else { p.muted }))
                    .child(strong(label).text_size(px(13.))),
            );
        }
        let options = row()
            .py(px(13.))
            .gap(px(12.))
            .flex_none()
            .child(strong("Appearance"))
            .child(spacer())
            .child(themes);
        let mut sections = self.focus_list(self.list("guide"), cx).child(options);
        if self.bluetooth.is_some() {
            sections = sections.child(
                row()
                    .flex_none()
                    .py(px(9.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(strong("Reconnect"))
                    .child(spacer())
                    .child(self.text_button(
                        "Bluetooth settings",
                        Some(Icon::External),
                        Action::BluetoothSettings,
                        cx,
                    )),
            );
        }
        let instructions = [
            (
                Icon::Swap,
                "Which system do I update?",
                "Keep the system where your device last worked. Select the other system or drag the device to its keycap.",
            ),
            (
                Icon::Adjust,
                "Edit a device",
                "Choose › then Settings. Use the tabs or keycaps to switch systems. Copy transfers one value.",
            ),
            (
                Icon::File,
                "Export and import",
                "Ctrl+E exports settings. Ctrl+I or drop a file to review it. Select a row, system or individual record.",
            ),
            (
                Icon::Bluetooth,
                "Pair with a PIN",
                "Choose Pair manually, then Enter PIN in Keyway. Wait for the device to request a code.",
            ),
            (
                Icon::Tag,
                "Address changes",
                "Check the accessory and channel. Edit only its saved identity address. A temporary address can change.",
            ),
            (
                Icon::Drive,
                "Open Windows",
                "Restart directly into Linux. Choose a drive, drop a Windows folder or open Windows/System32/config/SYSTEM.",
            ),
            (
                Icon::Lock,
                "Read-only drives",
                "Registry copies, read-only mounts and Windows drives that haven’t fully shut down stay read-only.",
            ),
            (
                Icon::Shield,
                "Undo",
                "A backup restores saved records while they still match. Live pairing and exported files are separate.",
            ),
            (
                Icon::Keyboard,
                "Shortcuts",
                "Ctrl+B fold  ·  Ctrl+O open  ·  Ctrl+F find  ·  Ctrl+A select all  ·  D switch direction  ·  Ctrl+R refresh  ·  Esc back",
            ),
        ];
        for (icon, title, detail) in instructions {
            sections = sections.child(
                row()
                    .items_start()
                    .flex_none()
                    .gap(px(14.))
                    .py(px(15.))
                    .border_t_1()
                    .border_color(p.line)
                    .child(icon.draw(21., p.accent))
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(4.))
                            .child(strong(title))
                            .child(self.subtle(detail).text_size(px(14.)).line_height(px(21.))),
                    ),
            );
        }
        column()
            .min_h(px(0.))
            .flex_1()
            .child(
                heading("Help & appearance")
                    .when(self.compact, |el| el.text_size(px(23.)))
                    .mt(px(7.))
                    .mb(px(4.)),
            )
            .child(sections)
            .child(
                self.bottom()
                    .child(self.subtle(format!("Keyway  {}", env!("CARGO_PKG_VERSION"))))
                    .when(!cx.reduce_motion(), |el| {
                        el.child(self.text_button(
                            if self.motion_paused { "Resume motion" } else { "Pause motion" },
                            Some(if self.motion_paused { Icon::Play } else { Icon::Pause }),
                            Action::PauseMotion,
                            cx,
                        ))
                    })
                    .when(cx.reduce_motion(), |el| {
                        el.child(self.subtle("Motion off in system settings"))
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
