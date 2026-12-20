use crate::{Device, DeviceAction, Direction, Operation, SettingEdit};
use gpui::{Context, Div, div, prelude::*, px};

use super::{
    Action, Dashboard, Icon, Page, Row,
    controls::{column, heading, row, strong},
    pages::count,
};

impl Dashboard {
    // Keep the question and destination above the scrollable changes.
    pub(super) fn review_heading(&self, title: String, note: String, dense: bool) -> Div {
        column()
            .flex_none()
            .pt(px(if self.compact {
                5.
            } else if dense {
                10.
            } else {
                28.
            }))
            .child(heading(title).when(self.compact, |el| el.text_size(px(20.)).line_height(px(26.))))
            .child(self.subtle(note).mt(px(if dense { 4. } else { 7. })).mb(px(if dense {
                12.
            } else {
                24.
            })))
    }

    fn side(
        &self,
        item: Row,
        windows: bool,
        device: Option<&Device>,
        removable: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let (icon, label) = if windows { (Icon::Windows, "Windows") } else { (Icon::Linux, "Linux") };
        let mut side = column()
            .flex_1()
            .min_w(px(0.))
            .gap(px(if self.compact { 3. } else { 6. }))
            .p(px(if self.compact { 11. } else { 16. }))
            .rounded(px(12.))
            .bg(p.hover);
        let mut header = row().gap(px(8.)).child(icon.draw(20., p.ink)).child(strong(label));
        let target = if windows { Direction::ToWindows } else { Direction::ToLinux };
        let pending = device.is_some_and(|d| self.queue.adding(d.id, target));
        if pending {
            header = header.child(super::controls::spacer()).child(self.subtle("Queued"));
        } else if removable && windows && device.is_some() && self.report.read_only.is_some() {
            header = header.child(super::controls::spacer()).child(
                self.hit("locked-windows", "Why is Windows read-only?", Action::Switch, cx)
                    .gap(px(5.))
                    .px(px(7.))
                    .h(px(29.))
                    .child(Icon::Lock.draw(15., p.muted))
                    .when(!self.compact, |el| el.child(self.subtle("Read-only"))),
            );
        } else if removable && let Some(d) = device {
            let action = DeviceAction { id: d.id, target, operation: Operation::Remove };
            let staged = self.queue.actions.contains(&action);
            let remove = self
                .hit(
                    if windows { "remove-windows" } else { "remove-linux" },
                    if staged { format!("Keep on {label}") } else { action.label().to_owned() },
                    Action::Stage(action),
                    cx,
                )
                .gap(px(5.))
                .px(px(7.))
                .h(px(29.))
                .child(if staged { Icon::Undo } else { Icon::Trash }.draw(15., p.muted))
                .when(!self.compact, |el| {
                    el.child(self.subtle(if staged { "Keep" } else { "Remove" }))
                });
            header = header.child(super::controls::spacer()).child(remove);
        }
        side = side.child(header.h(px(30.)).mb(px(3.)));
        if let Some(device) = device {
            side = side
                .child(div().child(device.label()).truncate())
                .child(self.data(device.id.address.to_string()))
                .child(self.subtle(device.transport.label()));
            if !matches!(self.page, Page::Manual(_)) {
                let n = self
                    .queue
                    .settings
                    .iter()
                    .filter(|s| s.id == device.id && s.target == target)
                    .count();
                side = side.child(
                    self.button(
                        if windows { "windows-settings" } else { "linux-settings" },
                        format!("{label} device settings"),
                        Action::OpenSettings(item, target),
                        cx,
                    )
                    .mt(px(4.))
                    .h(px(32.))
                    .px(px(7.))
                    .gap(px(7.))
                    .bg(p.line)
                    .hover(|el| el.bg(p.paper))
                    .child(Icon::Adjust.draw(16., p.ink))
                    .child(
                        strong(if n > 0 { format!("Settings · {n}") } else { "Settings".into() })
                            .text_size(px(13.)),
                    )
                    .child(super::controls::spacer())
                    .child(Icon::More.draw(14., p.muted)),
                );
            }
        } else {
            side = side.child(self.subtle("No matching pairing"));
        }
        side
    }

    pub(super) fn details(&self, item: Row, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let (device, pair) = self.entry(item);
        let windows = pair
            .map(|pair| &pair.windows)
            .or_else(|| self.report.editable(&self.queue, device.id, Direction::ToWindows).ok());
        let linux = pair
            .map(|pair| &pair.linux)
            .or_else(|| self.report.editable(&self.queue, device.id, Direction::ToLinux).ok());
        let icon = Icon::for_device(device.icon.as_deref(), &device.name);
        let name = heading(device.label()).truncate();
        let adapter = self.data(format!("Adapter   {}", device.id.adapter));
        let mut body = self.list("detail");
        body = if self.compact {
            body.pt(px(7.)).child(
                row()
                    .flex_none()
                    .gap(px(13.))
                    .child(icon.draw(31., p.ink))
                    .child(column().min_w(px(0.)).flex_1().child(name).child(adapter)),
            )
        } else {
            body.pt(px(24.))
                .child(icon.draw(42., p.ink))
                .child(name.mt(px(14.)))
                .child(adapter.mt(px(5.)))
        };
        let manual = matches!(self.page, Page::Manual(_));
        let adding =
            self.queue.actions.iter().any(|a| a.id == device.id && a.operation == Operation::Add);
        let removable = !manual && !adding && !matches!(item, Row::Suggested(_));
        body = body.child(
            row()
                .mt(px(if self.compact { 12. } else { 28. }))
                .mb(px(if self.compact { 14. } else { 22. }))
                .gap(px(12.))
                .items_stretch()
                .child(self.side(item, true, windows, removable, cx))
                .child(self.side(item, false, linux, removable, cx)),
        );
        let mut bottom =
            self.bottom().child(self.text_button("Back", Some(Icon::Back), Action::Back, cx));
        let removing = self
            .queue
            .actions
            .iter()
            .filter(|a| a.id == device.id && a.operation == Operation::Remove)
            .map(|a| a.target.target())
            .collect::<Vec<_>>();
        if !removing.is_empty() {
            body = body
                .child(strong(format!("Queued for removal from {}", removing.join(" and "))))
                .child(self.subtle("Choose Keep to cancel a removal.").mt(px(6.)));
            bottom = bottom.child(self.primary("Done", Icon::Check, Some(Action::Devices), cx));
        } else {
            match pair {
                Some(pair) if pair.blocked.is_some() => {
                    body = body
                        .child(strong("Pairing needs attention"))
                        .child(self.subtle(pair.blocked.clone().unwrap_or_default()));
                }
                Some(pair) if pair.can_sync(self.target_of(pair.link())) => {
                    let link = pair.link();
                    let selected = self.queue.links.contains(&link);
                    let label = if selected {
                        "Remove from queue"
                    } else if link.moves_address() {
                        if self.compact { "Keep Windows" } else { "Same device · Keep Windows" }
                    } else {
                        "Queue sync"
                    };
                    if link.moves_address() {
                        let evidence = if pair.same_identity {
                            "Both records share a saved Bluetooth identity."
                        } else {
                            "Only the names match. Check the device and channel before continuing."
                        };
                        body = body
                        .child(strong("Are these the same device?"))
                        .child(self.subtle(evidence).mt(px(6.)))
                        .child(
                            self.subtle("This moves the Linux pairing to the Windows address. Only continue if Windows worked last.")
                                .mb(px(14.)),
                        );
                        bottom = bottom.child(self.text_button(
                            "Different devices",
                            None,
                            Action::Different(link),
                            cx,
                        ));
                        if !selected
                            && self
                                .queue
                                .links
                                .iter()
                                .any(|other| other.windows == link.windows || other.linux == link.linux)
                        {
                            body = body.child(strong("This replaces your previous match.").mb(px(12.)));
                        }
                    }
                    let target = self.target_of(link);
                    body = body.child(strong(format!("Update on {}", target.target())));
                    for change in &pair.changes {
                        body = body.child(self.subtle(change.label()).mt(px(4.)));
                    }
                    if !link.moves_address() && self.report.read_only.is_none() {
                        let label = if target == Direction::ToLinux {
                            "Keep Linux instead"
                        } else {
                            "Keep Windows instead"
                        };
                        body = body.child(row().mt(px(10.)).child(self.text_button(
                            label,
                            Some(Icon::Swap),
                            Action::ReverseOne(link),
                            cx,
                        )));
                    }
                    bottom = bottom.child(self.primary(
                        label,
                        if selected { Icon::Close } else { Icon::Check },
                        Some(Action::Accept(link)),
                        cx,
                    ));
                }
                Some(_) => body = body.child(strong("Shared pairing values match.")),
                None if manual => (body, bottom) = self.setup_missing(item, body, bottom, cx),
                None => {
                    let target = if matches!(item, Row::Windows(_)) {
                        Direction::ToLinux
                    } else {
                        Direction::ToWindows
                    };
                    let action = DeviceAction { id: device.id, target, operation: Operation::Add };
                    let staged = self.queue.actions.contains(&action);
                    let issue =
                        device.problem.as_ref().or(device.import_issue.as_ref()).or_else(|| {
                            self.report.read_only.as_ref().filter(|_| target == Direction::ToWindows)
                        });
                    let explanation = match target {
                        Direction::ToLinux => {
                            "Use the Windows pairing on this adapter. Linux may ask you to trust the device when you reconnect."
                        }
                        Direction::ToWindows => {
                            "Save the Linux pairing to Windows. Restart into Windows to check the connection."
                        }
                    };
                    if staged {
                        body = body.child(strong(format!("Queued for {}", target.target()))).child(
                            self.subtle("You can edit the new pairing in Settings before applying.")
                                .mt(px(6.)),
                        );
                    } else {
                        body = body.child(strong(action.label())).child(
                            self.subtle(issue.map_or(explanation, String::as_str).to_string())
                                .mt(px(6.)),
                        );
                    }
                    if issue.is_none() && target == Direction::ToWindows {
                        body = body.child(
                            self.subtle(
                                "Windows may still need to set up this device and its drivers.",
                            )
                            .mt(px(4.)),
                        );
                    }
                    if staged {
                        bottom =
                            bottom.child(self.primary("Done", Icon::Check, Some(Action::Devices), cx));
                        body = body.child(row().mt(px(12.)).child(self.text_button(
                            "Remove from queue",
                            Some(Icon::Close),
                            Action::Stage(action),
                            cx,
                        )));
                    } else {
                        if issue.is_none() {
                            bottom = bottom.child(self.primary(
                                action.label(),
                                Icon::Plus,
                                Some(Action::Stage(action)),
                                cx,
                            ));
                        }
                        body = body.child(row().mt(px(12.)).child(self.text_button(
                            "Pair manually",
                            Some(Icon::Bluetooth),
                            Action::Manual(item),
                            cx,
                        )));
                    }
                }
            }
        }
        if pair.is_some_and(|p| p.partial) {
            body = body.child(
                self.subtle("Only the pairing types present on both systems can be compared.")
                    .mt(px(10.)),
            );
        }
        column().flex_1().min_h(px(0.)).child(body).child(bottom)
    }

    fn unqueue(
        &self,
        key: &'static str,
        index: usize,
        action: Action,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        self.hit((key, index), "Remove from queue", action, cx)
            .size(px(30.))
            .flex_none()
            .justify_center()
            .child(Icon::Close.draw(15., self.palette.muted))
    }

    fn changed_values(&self, old: String, new: String) -> Div {
        // Reserve the entire line for long names, including names with no
        // spaces. Both values must be readable before confirming a change.
        let stacked = old.len() + new.len() > if self.compact { 31 } else { 55 };
        let old = self.subtle(old).min_w(px(0.));
        let new = strong(new).text_size(px(14.)).min_w(px(0.));
        if stacked {
            let line = |label, value: Div| {
                row()
                    .w_full()
                    .items_start()
                    .child(self.subtle(label).w(px(44.)).flex_none())
                    .child(value.flex_1())
            };
            column().gap(px(2.)).child(line("From", old)).child(line("To", new))
        } else {
            row()
                .w_full()
                .gap(px(9.))
                .child(old)
                .child(Icon::Right.draw(14., self.palette.muted))
                .child(new)
        }
    }

    pub(super) fn preference_row(
        &self,
        device: &Device,
        edit: &SettingEdit,
        index: Option<usize>,
        cx: &Context<Self>,
    ) -> Div {
        let mut old = edit.field.display(device.settings.values.get(&edit.field).map(String::as_str));
        let mut new = edit.field.display(edit.value.as_deref());
        if index.is_none() {
            std::mem::swap(&mut old, &mut new);
        }
        let label = device.label();
        let duplicate = if index.is_some() {
            self.queue.settings.iter().any(|other| {
                other.target == edit.target
                    && other.id != edit.id
                    && self
                        .report
                        .editable(&self.queue, other.id, other.target)
                        .is_ok_and(|d| d.label() == label)
            })
        } else {
            self.report.undo.as_ref().is_some_and(|history| {
                history.settings.iter().any(|(d, other)| {
                    other.target == edit.target && other.id != edit.id && d.label() == label
                })
            })
        };
        let p = self.palette;
        row()
            .flex_none()
            .gap(px(14.))
            .py(px(if self.compact || self.queued() >= 6 { 8. } else { 13. }))
            .px(px(7.))
            .border_t_1()
            .border_color(p.line)
            .child(Icon::Adjust.draw(22., p.ink))
            .child(
                column()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(3.))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(strong(label).min_w(px(0.)).truncate())
                            .child(strong(format!("·  {}", edit.field.label())).flex_none()),
                    )
                    .when(duplicate, |el| {
                        el.child(self.data(format!(
                            "{}  ·  Adapter {}",
                            device.id.address,
                            device.id.adapter.suffix()
                        )))
                    })
                    .child(self.changed_values(old, new)),
            )
            .child(self.subtle(edit.target.target()).flex_none())
            .when_some(index, |el, i| {
                el.child(self.unqueue("drop-setting", i, Action::UnqueueSetting(i), cx))
            })
    }

    pub(super) fn review(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let plan = &self.queue;
        let mixed = plan.mixed();
        let destination =
            if plan.writes(Direction::ToLinux) { Direction::ToLinux } else { Direction::ToWindows };
        let target = destination.target();
        let source = destination.source();
        let managing = self.managing();
        let total = self.queued();
        let remove = plan.actions.iter().any(|a| a.operation == Operation::Remove);
        let (where_to, mut note) = if mixed {
            ("both systems", "Each arrow points to the system that will change.".to_owned())
        } else {
            (target, format!("Keep the pairings that last worked on {source}."))
        };
        let title = if self.extras.len() > 0 {
            note = if plan.is_empty() {
                "Check each action before you continue."
            } else {
                "Pairing and file export run after the saved changes."
            }
            .into();
            format!("Apply {}?", count(total, "change"))
        } else if managing {
            note = if remove {
                if plan
                    .actions
                    .iter()
                    .any(|a| a.operation == Operation::Remove && a.target == Direction::ToWindows)
                {
                    "Windows may still show the device name after removing its pairing.".into()
                } else {
                    "Linux will forget the selected pairings on this adapter.".into()
                }
            } else if !plan.settings.is_empty() {
                "Check the new values and where each change will be saved.".into()
            } else if !plan.links.is_empty() {
                "Check where each pairing will be added or updated.".into()
            } else {
                "Keep each original pairing and add it to the other system.".into()
            };
            if total == 1 {
                if !plan.settings.is_empty() {
                    format!("Update this setting on {target}?")
                } else if remove {
                    format!("Remove this pairing from {target}?")
                } else {
                    format!("Add this device to {target}?")
                }
            } else {
                format!("Apply {total} changes on {where_to}?")
            }
        } else {
            format!("Update {} on {where_to}?", count(total, "device"))
        };
        let dense = self.compact || total >= 6;
        let header = self.review_heading(title, note, dense);
        let mut summary = self.list("review");
        let pairs = if plan.is_empty() { Ok(vec![]) } else { self.report.review(plan) };
        let allowed = match self.extras.validate(&self.report, plan) {
            Ok(()) => true,
            Err(e) => {
                summary = summary.child(strong(e.to_string()).mb(px(12.)));
                false
            }
        };
        for (index, &action) in plan.actions.iter().enumerate() {
            let Ok(device) = self.report.action_device(action) else { continue };
            let remove = action.operation == Operation::Remove;
            let mut detail = column()
                .gap(px(2.))
                .min_w(px(0.))
                .flex_1()
                .child(strong(device.label()).truncate())
                .child(self.data(device.id.address.to_string()));
            if !self.compact {
                detail = detail.child(self.subtle(format!(
                    "{}  ·  Adapter {}",
                    device.transport.label(),
                    device.id.adapter
                )));
            }
            summary = summary.child(
                row()
                    .flex_none()
                    .gap(px(14.))
                    .border_t_1()
                    .border_color(p.line)
                    .px(px(7.))
                    .py(px(if dense { 8. } else { 15. }))
                    .child(Icon::for_device(device.icon.as_deref(), &device.name).draw(23., p.ink))
                    .child(detail)
                    .child(
                        row()
                            .flex_none()
                            .gap(px(7.))
                            .child(if remove { Icon::Trash } else { Icon::Plus }.draw(17., p.ink))
                            .child(strong(action.label()).text_size(px(14.))),
                    )
                    .child(self.unqueue("drop-action", index, Action::Stage(action), cx)),
            );
        }
        if let Ok(pairs) = pairs {
            for (index, pair) in pairs.iter().enumerate() {
                let icon = Icon::for_device(pair.linux.icon.as_deref(), &pair.label());
                let mut detail = column()
                    .gap(px(2.))
                    .min_w(px(0.))
                    .flex_1()
                    .child(strong(pair.label()).truncate())
                    .child(self.subtle(
                        pair.changes.iter().map(|c| c.label()).collect::<Vec<_>>().join("  ·  "),
                    ));
                if pair.link().moves_address() {
                    detail = detail.child(
                        self.data(format!("{} → {}", pair.linux.id.address, pair.windows.id.address)),
                    );
                } else if pairs
                    .iter()
                    .any(|other| other.link() != pair.link() && other.label() == pair.label())
                {
                    let id = pair.windows.id;
                    detail = detail.child(self.data(format!(
                        "{}  ·  Adapter {}",
                        id.address,
                        id.adapter.suffix()
                    )));
                }
                summary = summary.child(
                    row()
                        .border_t_1()
                        .border_color(p.line)
                        .gap(px(16.))
                        .px(px(7.))
                        .py(px(if dense { 8. } else { 14. }))
                        .flex_none()
                        .child(icon.draw(23., p.ink))
                        .child(detail)
                        .child({
                            let to_linux = plan.target(pair.link()) == Direction::ToLinux;
                            let (windows, linux) = if to_linux {
                                (self.subtle("Windows"), strong("Linux"))
                            } else {
                                (strong("Windows"), self.subtle("Linux"))
                            };
                            row()
                                .gap(px(8.))
                                .flex_none()
                                .child(windows.w(px(72.)).text_right())
                                .child(if to_linux { Icon::Right } else { Icon::Left }.draw(17., p.ink))
                                .child(linux.w(px(45.)))
                        })
                        .child(self.unqueue("drop-sync", index, Action::Toggle(pair.link()), cx)),
                );
            }
        }
        for (index, edit) in plan.settings.iter().enumerate() {
            if let Ok(device) = self.report.editable(plan, edit.id, edit.target) {
                summary = summary.child(self.preference_row(device, edit, Some(index), cx));
            }
        }
        for (index, req) in self.extras.pairings.iter().enumerate() {
            summary =
                summary.child(
                    row()
                        .gap(px(12.))
                        .border_t_1()
                        .border_color(p.line)
                        .py(px(14.))
                        .px(px(7.))
                        .flex_none()
                        .child(Icon::Bluetooth.draw(21., p.ink))
                        .child(
                            column()
                                .flex_1()
                                .min_w(px(0.))
                                .child(strong(req.name.clone().unwrap_or_default()).truncate())
                                .child(self.data(format!(
                                    "{}  ·  Adapter {}",
                                    req.address, req.source.adapter
                                ))),
                        )
                        .child(strong("Pair in Linux").text_size(px(14.)))
                        .child(self.unqueue("drop-peer", index, Action::UnqueuePair(index), cx)),
                );
        }
        if let Some(file) = &self.extras.export {
            summary = summary.child(
                row()
                    .gap(px(12.))
                    .border_t_1()
                    .border_color(p.line)
                    .py(px(14.))
                    .px(px(7.))
                    .flex_none()
                    .child(Icon::Windows.draw(21., p.ink))
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .child(strong("Save Windows app"))
                            .child(self.data(file.display().to_string())),
                    )
                    .child(self.unqueue("drop-app", 0, Action::UnqueueExport, cx)),
            );
        }
        let pairing = !self.extras.pairings.is_empty();
        let hint = if plan.is_empty() && pairing {
            "Keep the device in pairing mode. Approve the Linux prompt. Undo cannot reverse live pairing."
        } else if plan.is_empty() {
            "The companion contains no pairing data. Delete the file to remove it."
        } else if mixed {
            "Windows must be fully shut down. Bluetooth will disconnect briefly."
        } else if destination == Direction::ToLinux {
            "Bluetooth will disconnect briefly. Have a wired mouse or keyboard handy."
        } else {
            "This edits the Windows registry. Continue only after a full Windows restart."
        };
        let hint = if pairing && !plan.is_empty() {
            format!("{hint} Keep the device in pairing mode and approve the Linux prompt.")
        } else {
            hint.to_owned()
        };
        let safety = row()
            .flex_none()
            .gap(px(12.))
            .p(px(16.))
            .my(px(15.))
            .bg(p.hover)
            .rounded(px(12.))
            .child(Icon::Shield.draw(22., p.ink))
            .child(
                column()
                    .flex_1()
                    .gap(px(3.))
                    .child(strong(if plan.is_empty() {
                        "These actions are separate from saved pairings."
                    } else if self.extras.len() > 0 {
                        "Undo covers saved records only."
                    } else {
                        "A private backup is saved first."
                    }))
                    .child(self.subtle(hint)),
            );
        let bottom = self
            .bottom()
            .child(self.text_button("Back", Some(Icon::Back), Action::Back, cx))
            .child(self.primary("Apply changes", Icon::Check, allowed.then_some(Action::Apply), cx));
        column().flex_1().min_h(px(0.)).child(header).child(summary).child(safety).child(bottom)
    }
}
