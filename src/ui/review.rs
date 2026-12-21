use crate::{Device, DeviceAction, Direction, Operation, SettingEdit};
use gpui::{Context, Div, Hsla, SharedString, div, prelude::*, px, rgb};

use super::{
    Action, Dashboard, Icon, Page, Row,
    controls::{Tip, column, heading, row, spacer, strong},
    pages::count,
    theme::{BLUE, GOLD, NAVY},
};

impl Dashboard {
    // Keep the destination in the same position whether the operation is a
    // sync, add, removal, live pairing, or a restoration from the backup.
    pub(super) fn destination(&self, target: Direction, action: Option<Operation>) -> Div {
        let linux = target == Direction::ToLinux;
        let removal = action == Some(Operation::Remove);
        let p = self.palette;
        let (fill, ink) = if removal {
            (p.danger.opacity(0.10), p.danger)
        } else {
            super::routing::target_colors(target)
        };
        let icon = match action {
            Some(Operation::Remove) => Icon::Trash,
            Some(Operation::Add) => Icon::Plus,
            None if linux => Icon::Linux,
            None => Icon::Windows,
        };
        let prefix = match action {
            Some(Operation::Remove) => "Remove from ",
            Some(Operation::Add) => "Add to ",
            _ => "",
        };
        row()
            .justify_center()
            .flex_none()
            .gap(px(6.))
            .rounded(px(9.))
            .h(px(31.))
            .min_w(px(if self.compact { 94. } else { 106. }))
            .px(px(11.))
            .bg(fill)
            .child(icon.draw(16., ink))
            .child(strong(format!("{prefix}{}", target.target())).text_size(px(13.)).text_color(ink))
    }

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
            .when(!note.is_empty(), |el| {
                el.child(self.subtle(note).mt(px(if dense { 4. } else { 7. })))
            })
            .pb(px(if dense { 12. } else { 22. }))
    }

    /// What will happen to this device, in one place under the two records.
    /// Callers append an action, which stays centred beside the text.
    fn outcome(&self, icon: Icon, ink: Hsla, title: impl Into<SharedString>, note: &str) -> Div {
        row()
            .flex_none()
            .gap(px(8.))
            .px(px(if self.compact { 11. } else { 14. }))
            .py(px(if self.compact { 8. } else { 11. }))
            .rounded(px(13.))
            .bg(ink.opacity(if self.palette.dark { 0.10 } else { 0.07 }))
            .child(
                row()
                    .flex_1()
                    .min_w(px(0.))
                    .items_start()
                    .gap(px(12.))
                    .child(row().h(px(22.)).flex_none().child(icon.draw(19., ink)))
                    .child(
                        column()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(2.))
                            .child(strong(title).min_h(px(22.)))
                            .children(note.lines().map(|line| self.subtle(line.to_owned()))),
                    ),
            )
    }

    fn fact(&self, label: &'static str, value: Div) -> Div {
        row()
            .gap(px(8.))
            .child(self.subtle(label).w(px(if self.compact { 52. } else { 62. })).flex_none())
            .child(value.flex_1().min_w(px(0.)).text_color(self.palette.ink))
    }

    fn side(
        &self,
        item: Row,
        windows: bool,
        device: Option<&Device>,
        removable: bool,
        named: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let (icon, label) = if windows { (Icon::Windows, "Windows") } else { (Icon::Linux, "Linux") };
        let mut side = column()
            .flex_1()
            .min_w(px(0.))
            .gap(px(if self.compact { 3. } else { 6. }))
            .p(px(if self.compact { 11. } else { 16. }))
            .rounded(px(15.))
            .border_1()
            .border_color(p.line)
            .bg(p.tile);
        let key = row()
            .size(px(30.))
            .rounded(px(8.))
            .justify_center()
            .bg(rgb(if windows { BLUE } else { GOLD }))
            .child(icon.draw(18., if windows { gpui::white() } else { rgb(NAVY).into() }));
        let mut header = row().gap(px(9.)).child(key).child(strong(label).text_size(px(16.)));
        let target = if windows { Direction::ToWindows } else { Direction::ToLinux };
        let pending = device.is_some_and(|d| self.queue.adding(d.id, target));
        if pending {
            header = header.child(spacer()).child(self.subtle("Queued"));
        } else if removable && windows && device.is_some() && self.report.read_only.is_some() {
            header = header.child(spacer()).child(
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
            if staged {
                side = side.border_color(p.danger).bg(p.danger.opacity(0.06));
            }
            let group = if windows { "remove-windows" } else { "remove-linux" };
            let remove = self
                .button(
                    group,
                    if staged { format!("Keep on {label}") } else { action.label().to_owned() },
                    Action::Stage(action),
                    cx,
                )
                .group(group)
                .gap(px(5.))
                .px(px(7.))
                .h(px(29.))
                .hover(move |s| s.bg(p.danger.opacity(0.12)))
                .tooltip(move |_, cx| {
                    cx.new(|_| {
                        Tip(if staged { format!("Keep on {label}") } else { action.label().to_owned() }
                            .into())
                    })
                    .into()
                })
                // Stay quiet until pointed at: two red icons outweigh the page.
                .child(
                    if staged { Icon::Undo } else { Icon::Trash }
                        .draw(16., if staged { p.danger } else { p.muted })
                        .group_hover(group, move |s| s.text_color(p.danger)),
                )
                .when(staged, |el| el.child(self.subtle("Keep").text_color(p.danger)));
            header = header.child(spacer()).child(remove);
        }
        side = side.child(header.h(px(31.)).mb(px(if self.compact { 3. } else { 10. })));
        let Some(device) = device else {
            return side
                .bg(gpui::transparent_black())
                .border_dashed()
                .child(self.subtle("No matching pairing"));
        };
        side = side
            .when(named, |el| {
                el.child(self.fact("Name", div().text_size(px(13.)).truncate().child(device.label())))
            })
            .child(self.fact("Address", self.data(device.id.address.to_string())))
            .child(self.fact(
                "Type",
                div().text_size(px(13.)).line_height(px(19.)).child(device.transport.label()),
            ));
        if !matches!(self.page, Page::Manual(_)) {
            let n =
                self.queue.settings.iter().filter(|s| s.id == device.id && s.target == target).count();
            side = side.child(
                self.button(
                    if windows { "windows-settings" } else { "linux-settings" },
                    format!("{label} device settings"),
                    Action::OpenSettings(item, target),
                    cx,
                )
                .mt(px(8.))
                .h(px(36.))
                .px(px(7.))
                .gap(px(7.))
                .bg(p.hover)
                .hover(move |el| el.bg(p.tint))
                .child(Icon::Adjust.draw(16., p.ink))
                .child(
                    strong(if n > 0 { format!("Settings · {n}") } else { "Settings".into() })
                        .text_size(px(13.)),
                )
                .child(spacer())
                .child(Icon::More.draw(14., p.muted)),
            );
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
        let mut body =
            self.focus_list(self.list("detail").pt(px(if self.compact { 5. } else { 14. })), cx).child(
                row()
                    .flex_none()
                    .gap(px(15.))
                    .child(self.art.hardware(icon, if self.compact { 43. } else { 61. }, p.accent))
                    .child(
                        column()
                            .min_w(px(0.))
                            .flex_1()
                            .gap(px(3.))
                            .child(
                                heading(device.label()).truncate().when(self.compact, |el| {
                                    el.text_size(px(22.)).line_height(px(25.))
                                }),
                            )
                            .child(self.data(format!("Adapter   {}", device.id.adapter))),
                    )
                    .when(!matches!(self.page, Page::Manual(_)), |el| {
                        el.child(self.text_button(
                            "Export",
                            Some(Icon::Export),
                            Action::Config(super::config::FileAction::Open(Some(item))),
                            cx,
                        ))
                    }),
            );
        let manual = matches!(self.page, Page::Manual(_));
        let adding =
            self.queue.actions.iter().any(|a| a.id == device.id && a.operation == Operation::Add);
        let moving = self.address_pending(item);
        let removable = !manual && !adding && !moving && !matches!(item, Row::Suggested(_));
        // Show the saved name on both records as soon as either differs.
        let named = [windows, linux].into_iter().flatten().any(|d| d.label() != device.label());
        body = body.child(
            row()
                .mt(px(if self.compact { 12. } else { 28. }))
                .mb(px(if self.compact { 10. } else { 14. }))
                .gap(px(12.))
                .items_stretch()
                .child(self.side(item, true, windows, removable, named, cx))
                .child(self.side(item, false, linux, removable, named, cx)),
        );
        let mut bottom =
            self.bottom().child(self.text_button("Back", Some(Icon::Back), Action::Back, cx));
        let mut partial = pair.is_some_and(|p| p.partial);
        let removing = self
            .queue
            .actions
            .iter()
            .filter(|a| a.id == device.id && a.operation == Operation::Remove)
            .map(|a| a.target.target())
            .collect::<Vec<_>>();
        if moving {
            for edit in self.queue.settings.iter().filter(|e| {
                crate::Setting::LOCATION.contains(&e.field)
                    && (e.id == device.id
                        || pair.is_some_and(|p| p.windows.id == e.id || p.linux.id == e.id))
            }) {
                body = body.child(
                    row()
                        .py(px(5.))
                        .gap(px(12.))
                        .child(self.destination(edit.target, None))
                        .child(self.subtle(edit.field.label()))
                        .child(Icon::Right.draw(14., p.muted))
                        .child(strong(edit.field.display(edit.value.as_deref()))),
                );
            }
            bottom = bottom.child(self.primary("Done", Icon::Check, Some(Action::Devices), cx));
        } else if !removing.is_empty() {
            let title = format!("Queued for removal from {}", removing.join(" and "));
            body = body.child(self.outcome(
                Icon::Trash,
                p.danger,
                title,
                "Nothing changes until you apply.",
            ));
            bottom = bottom.child(self.primary("Done", Icon::Check, Some(Action::Devices), cx));
        } else {
            match pair {
                Some(pair) if pair.blocked.is_some() => {
                    body = body.child(self.outcome(
                        Icon::Warning,
                        p.warn,
                        "Pairing needs attention",
                        pair.blocked.as_deref().unwrap_or_default(),
                    ));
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
                            "Only the names match. Check the device and channel."
                        };
                        let mut note = format!(
                            "{evidence}\nUse the Windows address on Linux only if Windows worked last."
                        );
                        if !selected
                            && self
                                .queue
                                .links
                                .iter()
                                .any(|other| other.windows == link.windows || other.linux == link.linux)
                        {
                            note.push_str("\nThis replaces your previous match.");
                        }
                        body = body.child(
                            self.outcome(Icon::Cable, p.warn, "Are these the same device?", &note)
                                .mb(px(8.)),
                        );
                        bottom = bottom.child(self.text_button(
                            "Different devices",
                            None,
                            Action::Different(link),
                            cx,
                        ));
                    }
                    let target = self.target_of(link);
                    let changes = pair
                        .changes
                        .iter()
                        .map(|change| change.label())
                        .collect::<Vec<_>>()
                        .join("  ·  ");
                    let mut update = self.outcome(
                        if selected { Icon::Check } else { Icon::Right },
                        p.accent,
                        format!(
                            "{} {}",
                            if selected { "Queued to update" } else { "Update" },
                            target.target()
                        ),
                        &changes,
                    );
                    if !link.moves_address() && self.report.read_only.is_none() {
                        let label = if target == Direction::ToLinux {
                            "Keep Linux instead"
                        } else {
                            "Keep Windows instead"
                        };
                        update = update.child(self.text_button(
                            label,
                            Some(Icon::Swap),
                            Action::ReverseOne(link),
                            cx,
                        ));
                    }
                    body = body.child(update);
                    bottom = bottom.child(self.primary(
                        label,
                        if selected { Icon::Close } else { Icon::Check },
                        Some(Action::Accept(link)),
                        cx,
                    ));
                }
                Some(pair) => {
                    partial = false;
                    let (title, note) = if pair.partial {
                        ("Shared keys match", "Only shared pairing types can sync.")
                    } else {
                        ("In sync", "Windows and Linux hold the same pairing keys.")
                    };
                    body = body.child(self.outcome(Icon::CircleCheck, p.ok, title, note));
                }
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
                        Direction::ToLinux => "Linux may ask you to trust this device on reconnect.",
                        Direction::ToWindows => "Restart in Windows to finish driver setup.",
                    };
                    let os = target.target();
                    let status = if staged {
                        self.outcome(Icon::Check, p.accent, format!("Queued for {os}"), explanation)
                            .child(self.text_button(
                                "Remove from queue",
                                Some(Icon::Close),
                                Action::Stage(action),
                                cx,
                            ))
                    } else {
                        match issue {
                            Some(issue) => self.outcome(
                                Icon::Warning,
                                p.warn,
                                format!("Can’t be copied to {os}"),
                                issue,
                            ),
                            None => self.outcome(
                                Icon::Plus,
                                p.accent,
                                format!("Not on {os} yet"),
                                explanation,
                            ),
                        }
                        .child(self.text_button(
                            "Pair manually",
                            Some(Icon::Bluetooth),
                            Action::Manual(item),
                            cx,
                        ))
                    };
                    body = body.child(status);
                    if staged {
                        bottom =
                            bottom.child(self.primary("Done", Icon::Check, Some(Action::Devices), cx));
                    } else if issue.is_none() {
                        bottom = bottom.child(self.primary(
                            action.label(),
                            Icon::Plus,
                            Some(Action::Stage(action)),
                            cx,
                        ));
                    }
                }
            }
        }
        if partial {
            body = body.child(self.subtle("Only shared pairing types can sync.").mt(px(10.)));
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
        self.button((key, index), "Remove from queue", action, cx)
            .size(px(30.))
            .flex_none()
            .justify_center()
            .hover({
                let danger = self.palette.danger;
                move |s| s.bg(danger.opacity(0.12))
            })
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
            .py(px(if self.compact || self.queued() >= 6 { 6. } else { 13. }))
            .px(px(7.))
            .border_t_1()
            .border_color(p.line)
            .child(self.art.hardware(
                Icon::for_device(device.icon.as_deref(), &device.name),
                if self.compact { 31. } else { 40. },
                p.accent,
            ))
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
            .child(self.destination(edit.target, None))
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
        let where_to = if mixed { "both systems" } else { target };
        let note = if plan.settings.iter().any(|e| crate::Setting::LOCATION.contains(&e.field)) {
            "Only the saved address changes. A mismatch can prevent reconnection.".to_owned()
        } else if remove
            && plan
                .actions
                .iter()
                .any(|a| a.operation == Operation::Remove && a.target == Direction::ToWindows)
        {
            "Windows may still show the device name after removal.".into()
        } else if !mixed && !managing && self.extras.len() == 0 {
            format!("Keep the {source} pairing.")
        } else {
            String::new()
        };
        let title = if self.extras.len() > 0 {
            format!("Apply {}?", count(total, "change"))
        } else if managing {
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
        let mut summary = self.focus_list(self.list("review"), cx);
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
                    .child(self.art.hardware(
                        Icon::for_device(device.icon.as_deref(), &device.name),
                        if dense { 34. } else { 42. },
                        p.accent,
                    ))
                    .child(detail)
                    .child(self.destination(action.target, Some(action.operation)))
                    .child(self.unqueue("drop-action", index, Action::Stage(action), cx)),
            );
        }
        for (index, creation) in plan.creations.iter().enumerate() {
            let device = creation.device();
            summary = summary.child(
                row()
                    .flex_none()
                    .gap(px(14.))
                    .border_t_1()
                    .border_color(p.line)
                    .px(px(7.))
                    .py(px(if dense { 8. } else { 15. }))
                    .child(self.art.hardware(
                        Icon::for_device(device.icon.as_deref(), &device.name),
                        if dense { 34. } else { 42. },
                        p.accent,
                    ))
                    .child(
                        column()
                            .gap(px(2.))
                            .min_w(px(0.))
                            .flex_1()
                            .child(strong(device.label()).truncate())
                            .child(self.data(device.id.address.to_string()))
                            .child(self.subtle(format!(
                                "{}  ·  New pairing from the imported keys",
                                device.transport.label()
                            ))),
                    )
                    .child(self.destination(creation.target, Some(Operation::Add)))
                    .child(self.unqueue("drop-creation", index, Action::UnqueueCreation(index), cx)),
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
                        .child(self.art.hardware(icon, if dense { 34. } else { 42. }, p.accent))
                        .child(detail)
                        .child({
                            let target = plan.target(pair.link());
                            row()
                                .gap(px(9.))
                                .flex_none()
                                .child(self.subtle(target.source()))
                                .child(Icon::Right.draw(16., p.muted))
                                .child(self.destination(target, None))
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
                        .child(
                            strong(if req.manual_pin { "Pair with PIN" } else { "Pair in Linux" })
                                .text_size(px(14.)),
                        )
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
            "Keep the device in pairing mode. Live pairing cannot be undone."
        } else if plan.is_empty() {
            "The Windows app contains no pairing data."
        } else if mixed {
            "Windows must be fully shut down. Bluetooth will disconnect briefly."
        } else if destination == Direction::ToLinux {
            "Bluetooth will disconnect briefly. Keep a wired input device handy."
        } else {
            "Windows registry edit. Continue only after a full Windows restart."
        };
        let hint = if pairing && !plan.is_empty() {
            format!("{hint} Keep the device in pairing mode.")
        } else {
            hint.to_owned()
        };
        let safety = row()
            .flex_none()
            .gap(px(12.))
            .p(px(if dense { 9. } else { 15. }))
            .my(px(if dense { 8. } else { 15. }))
            .bg(if remove { p.danger.opacity(0.08) } else { p.tint })
            .rounded(px(13.))
            .child(Icon::Shield.draw(23., if remove { p.danger } else { p.accent }))
            .child(
                column()
                    .flex_1()
                    .gap(px(3.))
                    .when(!plan.is_empty(), |el| {
                        el.child(strong(if self.extras.len() > 0 {
                            "Undo covers saved records only."
                        } else {
                            "Private backup before applying"
                        }))
                    })
                    .child(self.subtle(hint)),
            );
        let bottom = self
            .bottom()
            .child(self.text_button("Back", Some(Icon::Back), Action::Back, cx))
            .child(self.primary("Apply changes", Icon::Check, allowed.then_some(Action::Apply), cx));
        column().flex_1().min_h(px(0.)).child(header).child(summary).child(safety).child(bottom)
    }
}
