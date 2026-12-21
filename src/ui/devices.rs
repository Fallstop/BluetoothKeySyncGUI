use std::collections::BTreeMap;

use crate::{Device, DeviceAction, Direction, Link, Operation, Pair, Transport};
use gpui::{Context, Div, Hsla, Role, Toggled, Window, prelude::*, px};

use super::{
    Action, Dashboard, Icon, Row,
    controls::{Tip, column, heading, row, spacer, strong},
    input::{Changed, Input},
    pages::count,
    routing::{Drag, Transfer},
};

// Only a two-way selector needs its own tab stops. A fixed destination
// and a status belong to the row's existing action and accessible name.
enum RowControl {
    Status(Icon, &'static str, Hsla),
    Target(Direction, Icon, &'static str),
    Selector(Link),
}

fn matches_query(device: &Device, query: &str) -> bool {
    let kind = match Icon::for_device(device.icon.as_deref(), &device.name) {
        Icon::Keyboard => "keyboard",
        Icon::Mouse => "mouse trackball",
        Icon::Trackpad => "touchpad trackpad",
        Icon::Watch => "watch wearable",
        Icon::Headphones => "audio headphones headset",
        Icon::Earbuds => "audio earbuds headphones headset",
        Icon::Speaker => "audio speakers",
        Icon::Gamepad => "gaming controller gamepad",
        Icon::Phone => "phone",
        Icon::Laptop => "laptop computer",
        _ => "bluetooth",
    };
    let address = query.replace([':', '-'], "");
    kind.contains(query)
        || device.icon.as_deref().is_some_and(|icon| icon.contains(query))
        || (matches!(device.transport, Transport::LowEnergy | Transport::Dual)
            && matches!(query, "le" | "ble" | "low energy"))
        || device.transport.label().to_lowercase().contains(query)
        || device.label().to_lowercase().contains(query)
        || device.name.to_lowercase().contains(query)
        || (!address.is_empty()
            && address.bytes().all(|b| b.is_ascii_hexdigit())
            && (device.id.address.compact().contains(&address)
                || device.id.adapter.compact().contains(&address)))
}

impl Dashboard {
    pub(super) fn find_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filter.is_none() {
            let input = cx.new(Input::search);
            cx.subscribe(&input, |this, _, _: &Changed, cx| {
                this.devices_scroll.set_offset(Default::default());
                cx.notify();
            })
            .detach();
            self.filter = Some(input);
        }
        if let Some(input) = &self.filter {
            input.update(cx, |input, cx| input.focus_search(window, cx));
        }
    }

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

    pub(super) fn address_pending(&self, item: Row) -> bool {
        let (device, pair) = self.entry(item);
        self.queue.moving(device.id)
            || pair.is_some_and(|p| self.queue.moving(p.windows.id) || self.queue.moving(p.linux.id))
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
        let pairing = self.extras.pairings.iter().position(|p| p.source == device.id);
        let selected = staged.is_some()
            || pairing.is_some()
            || pair.is_some_and(|pair| self.queue.links.contains(&pair.link()));
        let detail = Action::Detail(item);
        let mut action = detail;
        let mut transfer = None;
        let mut subtitle = device.transport.label().to_owned();
        let control = if self.address_pending(item) {
            RowControl::Status(Icon::Tag, "Address edit", p.accent)
        } else if let Some(peer) = pairing {
            action = Action::UnqueuePair(peer);
            RowControl::Target(Direction::ToLinux, Icon::Linux, "Pair in Linux")
        } else {
            match (staged.or(add), pair) {
                (Some(edit), _) if edit.operation == Operation::Add => {
                    action = Action::Stage(edit);
                    transfer = Some(Transfer::Add(edit));
                    RowControl::Target(edit.target, Icon::Plus, edit.label())
                }
                (Some(edit), _) => {
                    let both = self.queue.actions.iter().filter(|a| a.id == device.id).count() > 1;
                    action = if both { detail } else { Action::Stage(edit) };
                    let text = if both { "Remove from both" } else { edit.label() };
                    RowControl::Status(Icon::Trash, text, p.danger)
                }
                (_, Some(pair)) if pair.blocked.is_some() => {
                    RowControl::Status(Icon::Warning, "Check pairing", p.muted)
                }
                (_, Some(pair)) if pair.link().moves_address() && !selected => {
                    RowControl::Status(Icon::Cable, "Check match", p.warn)
                }
                (_, Some(pair)) if pair.can_sync(self.target_of(pair.link())) => {
                    let link = pair.link();
                    action = Action::Toggle(link);
                    if pair.partial {
                        subtitle.push_str("  ·  Shared keys only");
                    }
                    if link.moves_address() {
                        subtitle.push_str("  ·  New address");
                    } else {
                        transfer = Some(Transfer::Pair(link));
                    }
                    if link.moves_address() || self.report.read_only.is_some() {
                        RowControl::Target(Direction::ToLinux, Icon::Linux, "Update Linux")
                    } else {
                        RowControl::Selector(link)
                    }
                }
                (_, Some(pair)) => {
                    let message = if pair.partial { "Shared keys match" } else { "In sync" };
                    RowControl::Status(Icon::CircleCheck, message, p.ok)
                }
                (_, None) if matches!(item, Row::Linux(_)) && self.report.read_only.is_some() => {
                    RowControl::Status(Icon::Lock, "Read-only", p.muted)
                }
                (_, None) => RowControl::Status(Icon::Warning, "Check pairing", p.muted),
            }
        };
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
        let title = match control {
            RowControl::Selector(link) => {
                format!("Update {label} on {}", self.target_of(link).target())
            }
            RowControl::Target(..) if pairing.is_some() => format!("Cancel Linux pairing for {label}"),
            RowControl::Status(_, text, _) if action == detail => format!("{label} · {text} · Details"),
            RowControl::Status(_, text, _) | RowControl::Target(_, _, text) => {
                format!("{text} · {label}")
            }
        };
        let drag = transfer.filter(|_| !self.layout.folded).map(|transfer| Drag {
            transfer,
            label: label.clone(),
            icon,
        });
        let body = self
            .hit(("device", index), title, action, cx)
            .aria_description(subtitle.clone())
            .group("device-row")
            .pl(px(8.))
            .gap(px(4.))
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
            .when_some(drag, |el, drag| {
                el.on_drag(drag, |drag, position, _, cx| cx.new(|_| drag.preview(position)))
            })
            .child(self.art.hardware(icon, if self.compact { 35. } else { 42. }, p.accent))
            .child(
                column()
                    .mx(px(8.))
                    .min_w(px(0.))
                    .flex_1()
                    .gap(px(1.))
                    .child(strong(label.clone()).truncate())
                    .child(self.subtle(subtitle).truncate()),
            );
        let mut route = None;
        let body = match control {
            RowControl::Status(icon, text, color) => body.child(self.row_status(icon, text, color)),
            RowControl::Target(target, icon, text) => {
                body.child(self.single_target(target, icon, text, selected))
            }
            RowControl::Selector(link) => {
                // Match the one-pixel focus border on rows that own their status.
                route = Some(self.selector(index, link, &label, selected, cx).mr(px(1.)));
                body
            }
        }
        .when(action == detail, |el| {
            el.child(row().w(px(30.)).flex_none().justify_center().child(Icon::More.draw(17., p.muted)))
        });
        row()
            .flex_none()
            .w_full()
            .h(px(if self.compact { 54. } else { 67. }))
            .border_t_1()
            .border_color(p.line)
            .py(px(3.))
            .gap(px(4.))
            .child(body)
            .children(route)
            .when(action != detail, |el| {
                el.child(
                    self.hit(("details", index), format!("Details for {label}"), detail, cx)
                        .w(px(30.))
                        .flex_none()
                        .h(px(36.))
                        .justify_center()
                        .tooltip(|_, cx| cx.new(|_| Tip("Details and settings".into())).into())
                        .child(Icon::More.draw(17., p.muted)),
                )
            })
    }

    pub(super) fn devices(&self, cx: &Context<Self>) -> Div {
        let items = self.items();
        let p = self.palette;
        let query = self
            .filter
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let can_select = self.selectable().next().is_some();
        let selected = self.queued();
        let mut list = self.focus_list(self.list("devices"), cx);
        let mut names = BTreeMap::new();
        for &item in &items {
            *names.entry(self.entry(item).0.label()).or_insert(0) += 1;
        }
        let mut visible = 0;
        for &item in &items {
            let (device, pair) = self.entry(item);
            if !query.is_empty()
                && !pair.map_or_else(
                    || matches_query(device, &query),
                    |p| matches_query(&p.windows, &query) || matches_query(&p.linux, &query),
                )
            {
                continue;
            }
            let duplicate = names[&device.label()] > 1;
            let device = self.item(visible, item, duplicate, cx);
            list = list.child(self.present_row(device, visible));
            visible += 1;
        }
        if visible == 0 {
            let (title, hint) = if items.is_empty() {
                ("No paired devices", "Pair a device in either system, then refresh.")
            } else {
                ("No results", "Try another name or a Bluetooth address.")
            };
            list = list.child(
                column()
                    .items_center()
                    .py(px(40.))
                    .gap(px(10.))
                    .child(
                        if items.is_empty() { Icon::Bluetooth } else { Icon::Search }
                            .draw(32., p.accent),
                    )
                    .child(strong(title))
                    .child(self.subtle(hint)),
            );
        }
        if self.report.skipped > 0 {
            list = list.child(
                self.subtle(format!("Skipped {} unreadable pairing records.", self.report.skipped))
                    .py(px(10.)),
            );
        }
        let summary = if selected > 0 {
            format!("{} queued", count(selected, if self.managing() { "change" } else { "device" }))
        } else if self.report.read_only.is_some() {
            "Windows read-only".to_owned()
        } else {
            String::new()
        };
        let toolbar = row()
            .flex_none()
            .h(px(if self.compact { 51. } else { 69. }))
            .gap(px(4.))
            .when(self.filter.is_none(), |bar| {
                bar.child(heading("Devices").when(self.compact, |el| el.text_size(px(24.))))
                    .child(
                        strong(items.len().to_string())
                            .ml(px(6.))
                            .text_color(p.muted)
                            .text_size(px(15.)),
                    )
                    .child(spacer())
                    .when(can_select && !self.all_selected(), |el| {
                        el.child(self.text_button("Select all", None, Action::SelectAll, cx))
                    })
                    .when(selected > 0, |el| {
                        el.child(self.text_button("Clear", None, Action::ClearQueue, cx))
                    })
                    .when(can_select || selected > 0, |el| {
                        el.child(gpui::div().mx(px(4.)).w(px(1.)).h(px(17.)).bg(p.line))
                    })
                    .child(self.tool(
                        "Export settings  ·  Ctrl+E",
                        Icon::Export,
                        super::config::EXPORT,
                        cx,
                    ))
                    .child(self.tool(
                        "Import settings  ·  Ctrl+I",
                        Icon::Import,
                        super::config::IMPORT,
                        cx,
                    ))
                    .child(self.tool("Find a device", Icon::Search, Action::FindDevice, cx))
            })
            .when_some(self.filter.as_ref(), |bar, input| {
                bar.child(Icon::Search.draw(18., p.muted))
                    .child(gpui::div().flex_1().min_w(px(0.)).mx(px(8.)).child(input.clone()))
                    .child(self.subtle(format!("{visible} of {}", items.len())))
                    // Enter and Tab should reach the first result. Escape
                    // always closes search, even while focus is in the list.
                    .child(
                        self.tool("Close search", Icon::Close, Action::CloseFind, cx)
                            .tab_stop(visible == 0),
                    )
            });
        column().flex_1().min_h(px(0.)).child(toolbar).child(list).child(
            self.bottom()
                .child(self.text_button("Drives", Some(Icon::Eject), Action::Back, cx))
                .child(spacer())
                .child(self.subtle(summary).min_w(px(0.)).truncate().mr(px(6.)))
                .child(self.primary(
                    "Review",
                    Icon::Right,
                    (selected > 0).then_some(Action::Review),
                    cx,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Id, Setting};

    #[test]
    fn search_finds_the_original_name_alias_kind_and_both_addresses() {
        let mut device = Device {
            id: Id {
                adapter: "12:34:56:78:90:CD".parse().unwrap(),
                address: "C2:B0:34:17:00:02".parse().unwrap(),
            },
            name: "WH-1000XM5".into(),
            transport: Transport::Dual,
            icon: None,
            problem: None,
            import_issue: None,
            settings: Default::default(),
        };
        device.settings.values.insert(Setting::Alias, "Studio cans".into());
        for query in ["studio", "1000xm5", "headset", "ble", "b0:34", "90-cd", "c2b034170002"] {
            assert!(matches_query(&device, query), "{query}");
        }
        for query in ["mouse", "12:99", "--", ":"] {
            assert!(!matches_query(&device, query), "{query}");
        }
    }
}
