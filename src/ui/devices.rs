use std::collections::BTreeMap;

use crate::{Device, DeviceAction, Direction, Operation, Pair};
use gpui::{Context, Div, Role, Toggled, prelude::*, px};

use super::{
    Action, Dashboard, Icon, Row,
    controls::{column, heading, row, spacer, strong},
    motion::Bridge,
    pages::count,
};

impl Dashboard {
    fn items(&self) -> Vec<Row> {
        let r = &self.report;
        let mut rows = Vec::new();
        for (index, pair) in r.pairs.iter().enumerate() {
            if pair.can_sync(self.queue.direction) {
                rows.push(Row::Pair(index));
            }
        }
        let visible = |p: &Pair| !self.separate.contains(&p.link());
        rows.extend(
            (0..r.suggestions.len()).filter(|i| visible(&r.suggestions[*i])).map(Row::Suggested),
        );
        for (index, pair) in r.pairs.iter().enumerate() {
            if !pair.can_sync(self.queue.direction) {
                rows.push(Row::Pair(index));
            }
        }
        for (index, item) in r.windows_only.iter().enumerate() {
            if !r.suggestions.iter().any(|p| visible(p) && p.windows.id == item.id) {
                rows.push(Row::Windows(index));
            }
        }
        for (index, item) in r.linux_only.iter().enumerate() {
            if !r.suggestions.iter().any(|p| visible(p) && p.linux.id == item.id) {
                rows.push(Row::Linux(index));
            }
        }
        rows
    }

    pub(super) fn entry(&self, item: Row) -> (&Device, Option<&Pair>) {
        let pair = match item {
            Row::Pair(n) => &self.report.pairs[n],
            Row::Suggested(n) => &self.report.suggestions[n],
            Row::Windows(n) => return (&self.report.windows_only[n], None),
            Row::Linux(n) => return (&self.report.linux_only[n], None),
        };
        let device = if pair.linux.name.is_empty() { &pair.windows } else { &pair.linux };
        (device, Some(pair))
    }

    fn item(&self, index: usize, item: Row, duplicate: bool, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let (device, pair) = self.entry(item);
        let mut label = device.label();
        let icon = Icon::for_device(device.icon.as_deref(), &label);
        let staged = self.queue.actions.iter().find(|a| a.id == device.id).copied();
        let add = match item {
            Row::Windows(_) => Some(Direction::ToLinux),
            Row::Linux(_) if self.report.read_only.is_none() => Some(Direction::ToWindows),
            _ => None,
        }
        .filter(|_| device.problem.is_none() && device.import_issue.is_none())
        .map(|target| DeviceAction { id: device.id, target, operation: Operation::Add });
        let selected =
            staged.is_some() || pair.is_some_and(|pair| self.queue.links.contains(&pair.link()));
        let detail = Action::Detail(item);
        let mut action = detail;
        let mut status = row().flex_none().gap(px(6.));
        let mut subtitle = device.transport.label().to_owned();
        if let Some(peer) = self.extras.pairings.iter().position(|p| p.source == device.id) {
            action = Action::UnqueuePair(peer);
            status = status
                .child(strong("Pair in Linux").text_size(px(13.)))
                .child(self.checkbox(index, true));
        } else {
            match (staged.or(add), pair) {
                (Some(edit), _) => {
                    let both = edit.operation == Operation::Remove
                        && self.queue.actions.iter().filter(|a| a.id == device.id).count() > 1;
                    action = if both { detail } else { Action::Stage(edit) };
                    status = status
                        .child(
                            if edit.operation == Operation::Remove { Icon::Trash } else { Icon::Plus }
                                .draw(16., p.ink),
                        )
                        .child(
                            strong(if both { "Remove from both" } else { edit.label() })
                                .text_size(px(13.)),
                        )
                        .child(self.checkbox(index, staged.is_some()));
                }
                (_, Some(pair)) if pair.blocked.is_some() => {
                    status = status
                        .child(Icon::Warning.draw(16., p.muted))
                        .child(self.subtle("Check pairing"));
                }
                (_, Some(pair)) if pair.link().moves_address() && !selected => {
                    status = status
                        .child(Icon::Cable.draw(17., p.ink))
                        .child(strong("Check match").text_size(px(13.)));
                }
                (_, Some(pair)) if pair.can_sync(self.target_of(pair.link())) => {
                    action = Action::Toggle(pair.link());
                    if pair.link().moves_address() {
                        subtitle.push_str("  ·  New address");
                        status = status.child(
                            row()
                                .gap(px(6.))
                                .mr(px(19.))
                                .child(Icon::Windows.draw(15., p.ink))
                                .child(Icon::Right.draw(17., p.ink))
                                .child(Icon::Linux.draw(16., p.ink)),
                        );
                    }
                    if pair.partial {
                        subtitle.push_str("  ·  Shared keys only");
                    }
                    if !pair.link().moves_address() && self.report.read_only.is_none() {
                        let target = self.target_of(pair.link());
                        let ink = if selected { p.ink } else { p.muted };
                        let name = format!(
                            "{} to {}. Reverse direction for {label}",
                            target.source(),
                            target.target()
                        );
                        status = status.child(
                            self.hit(("direction", index), name, Action::ReverseOne(pair.link()), cx)
                                .track_focus(&self.rows[index][2])
                                .gap(px(6.))
                                .px(px(9.))
                                .mr(px(10.))
                                .h(px(32.))
                                .child(Icon::Windows.draw(15., ink))
                                .child(self.turn_arrow(index, target, ink))
                                .child(Icon::Linux.draw(16., ink)),
                        );
                    }
                    status = status.child(self.checkbox(index, selected));
                }
                (_, Some(pair)) => {
                    let message = if pair.partial { "Shared keys match" } else { "In sync" };
                    status =
                        status.child(Icon::CircleCheck.draw(16., p.muted)).child(self.subtle(message));
                }
                (_, None) => {
                    let locked = matches!(item, Row::Linux(_)) && self.report.read_only.is_some();
                    status = status
                        .child(if locked { Icon::Lock } else { Icon::Warning }.draw(16., p.muted))
                        .child(self.subtle(if locked { "Read-only" } else { "Check pairing" }));
                }
            }
        }
        let settings = self
            .queue
            .settings
            .iter()
            .filter(|e| {
                e.id == device.id || pair.is_some_and(|p| p.windows.id == e.id || p.linux.id == e.id)
            })
            .count();
        if settings > 0 {
            subtitle = format!("{}  ·  {} queued", subtitle, count(settings, "edit"));
        }
        if duplicate {
            label.push_str(&format!("  ·  {}", device.id.address.suffix()));
            if let Some(pair) = pair.filter(|p| p.link().moves_address()) {
                subtitle = format!(
                    "Windows {}  ·  Linux {}",
                    pair.windows.id.address.suffix(),
                    pair.linux.id.address.suffix()
                );
            } else {
                subtitle.push_str(&format!("  ·  Adapter {}", device.id.adapter.suffix()));
            }
        }
        let title = match action {
            Action::Stage(edit) => format!("{} · {label} · {subtitle}", edit.label()),
            _ => format!("{label} · {subtitle}"),
        };
        let body = self
            .hit(("device", index), title, action, cx)
            .track_focus(&self.rows[index][0])
            .px(px(9.))
            .gap(px(16.))
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .when(matches!(action, Action::Toggle(_) | Action::Stage(_)), |el| {
                el.role(Role::CheckBox).aria_toggled(if selected {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .child(icon.draw(24., p.ink))
            .child(
                column()
                    .min_w(px(0.))
                    .flex_1()
                    .gap(px(1.))
                    .child(strong(label.clone()).truncate())
                    .child(self.subtle(subtitle).truncate()),
            )
            .child(status);
        row()
            .flex_none()
            .w_full()
            .h(px(if self.compact { 50. } else { 52. }))
            .border_t_1()
            .border_color(p.line)
            .py(px(2.))
            .child(body)
            .child(
                self.hit(("details", index), format!("Details for {label}"), detail, cx)
                    .track_focus(&self.rows[index][1])
                    .w(px(32.))
                    .h(px(36.))
                    .justify_center()
                    .child(Icon::More.draw(16., p.muted)),
            )
    }

    pub(super) fn devices(&self, cx: &Context<Self>) -> Div {
        let items = self.items();
        let can_select = self.selectable().next().is_some();
        let selected = self.queued();
        let mut list = self.list("devices");
        if items.is_empty() {
            list = list.child(
                column()
                    .items_center()
                    .py(px(38.))
                    .gap(px(12.))
                    .child(Icon::Bluetooth.draw(30., self.palette.muted))
                    .child(strong("No paired devices"))
                    .child(self.subtle("Pair a device in either system, then refresh.")),
            );
        }
        let mut names = BTreeMap::new();
        for &item in &items {
            *names.entry(&self.entry(item).0.name).or_insert(0) += 1;
        }
        for (index, &item) in items.iter().enumerate() {
            let name = &self.entry(item).0.name;
            let duplicate = !name.is_empty() && names[name] > 1;
            let device = self.item(index, item, duplicate, cx);
            list = list.child(self.present_row(device, index));
        }
        if self.report.skipped > 0 {
            list = list.child(
                self.subtle(format!("Skipped {} unreadable pairing records.", self.report.skipped))
                    .py(px(10.)),
            );
        }
        let summary = if self.managing() {
            format!("{} queued", count(selected, "change"))
        } else if selected > 0 {
            format!("{} queued", count(selected, "device"))
        } else if can_select {
            "Select devices to sync".to_owned()
        } else if !self.report.suggestions.is_empty() {
            "Check the suggested matches".to_owned()
        } else if self.report.pairs.iter().any(|p| p.blocked.is_some()) {
            "Check pairing details".to_owned()
        } else if self.report.pairs.is_empty() {
            "Choose a device to add".to_owned()
        } else {
            "Shared pairings match".to_owned()
        };
        column()
            .flex_1()
            .min_h(px(0.))
            .child(self.bridge(Bridge::Switch, Some(cx)))
            .child(
                row()
                    .flex_none()
                    .h(px(if self.compact { 44. } else { 54. }))
                    .gap(px(10.))
                    .child(heading("Devices"))
                    .child(self.subtle(items.len().to_string()).text_size(px(16.)))
                    .child(spacer())
                    .when(can_select && !self.all_selected(), |el| {
                        el.child(self.text_button("Select all", None, Action::SelectAll, cx))
                    })
                    .when(selected > 0, |el| {
                        el.child(self.text_button("Clear queue", None, Action::ClearQueue, cx))
                    }),
            )
            .child(list)
            .child(
                self.bottom()
                    .child(self.text_button("Drives", Some(Icon::Back), Action::Back, cx))
                    .child(spacer())
                    .when(!self.compact, |el| el.child(self.subtle(summary).mr(px(10.))))
                    .child(self.primary(
                        "Review changes",
                        Icon::Right,
                        (selected > 0).then_some(Action::Review),
                        cx,
                    )),
            )
    }
}
