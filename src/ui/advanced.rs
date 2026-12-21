//! The form is a local draft across both tabs. Only the footer merges it into
//! the same selection used by device rows, final review and the worker.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use gpui::{Context, Div, Entity, Role, ScrollHandle, Toggled, div, prelude::*, px, rgb};

use super::{
    Action, Dashboard, Icon as Glyph, Page, Row,
    controls::{Tip, column, heading, row, spacer, strong},
    input::{Changed, Input},
    pages::count,
    theme::{BLUE, GOLD, NAVY},
};
use crate::{Control, Device, Direction, Selection, Setting, Setting::*, Values};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Group {
    Identity,
    Timing,
    Hardware,
    Keys,
    Details,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Side(Direction),
    Toggle(Setting),
    Choose(Setting, &'static str),
    Step(Setting, i32),
    Copy(Setting),
    Revert(Setting),
    Default(Setting),
    Expand(Group),
    Reveal,
    Timing(bool),
    HardwareReset,
    Queue,
}

struct Form {
    device: Device,
    values: Values,
    fields: BTreeMap<Setting, Entity<Input>>,
    expanded: BTreeSet<Group>,
    locked: Option<String>,
    /// Why the pairing keys cannot be edited, when the rest of the form can
    /// differ: keys live with the pairing, preferences in a display cache.
    sealed: Option<String>,
    /// Secrets show as fingerprints until asked for.
    revealed: bool,
}

impl Form {
    fn new(
        device: Device,
        side: Direction,
        queue: &Selection,
        locked: Option<String>,
        sealed: Option<String>,
        cx: &mut Context<Dashboard>,
    ) -> Self {
        let values = device.settings.edited(&queue.settings, device.id, side);
        let mut form = Self {
            device,
            values,
            fields: BTreeMap::new(),
            expanded: BTreeSet::new(),
            locked,
            sealed,
            revealed: false,
        };
        for key in Setting::ALL {
            if form.frozen(key)
                || !key.supports(side, &form.device)
                || !matches!(key.control(), Control::Text | Control::Number(..) | Control::Key)
            {
                continue;
            }
            let text = form.values.get(&key).map(String::as_str).unwrap_or_default();
            let hint = if key.is_key() { "Not saved" } else { "Default" };
            let input = cx.new(|cx| Input::new(key.label(), text, cx).hint(hint));
            cx.subscribe(&input, |this, _, _: &Changed, cx| {
                if matches!(this.info, Some(super::Notice::Discard(_))) {
                    this.info = None;
                }
                cx.notify();
            })
            .detach();
            form.fields.insert(key, input);
        }
        form
    }
    fn frozen(&self, field: Setting) -> bool {
        if field.is_key() { self.sealed.is_some() } else { self.locked.is_some() }
    }
    fn value<'a>(&'a self, field: Setting, cx: &'a Context<Dashboard>) -> Option<&'a str> {
        if let Some(input) = self.fields.get(&field) {
            let value = input.read(cx).value();
            (!value.is_empty()).then_some(value)
        } else {
            self.values.get(&field).map(String::as_str)
        }
    }
    fn old(&self, field: Setting) -> Option<&str> {
        self.device.settings.values.get(&field).map(String::as_str)
    }
    fn put(&mut self, field: Setting, value: Option<String>, cx: &mut Context<Dashboard>) {
        if self.frozen(field) {
            return;
        }
        if let Some(input) = self.fields.get(&field) {
            input.update(cx, |input, cx| input.set(value.as_deref().unwrap_or_default(), cx));
        }
        if let Some(value) = value {
            self.values.insert(field, value);
        } else {
            self.values.remove(&field);
        }
    }
}

pub(super) struct Editor {
    side: Direction,
    forms: BTreeMap<Direction, Form>,
}

impl Editor {
    pub(super) fn side(&self) -> Direction {
        self.side
    }

    pub(super) fn available(&self, os: Direction) -> bool {
        self.forms.contains_key(&os)
    }

    /// Copy only the requested field. Never overwrite a second tab when
    /// switching sides, and use its current draft when it has been edited.
    fn counterpart<'a>(&'a self, key: Setting, cx: &'a Context<Dashboard>) -> Option<&'a str> {
        let other = self.side.reverse();
        let source = self.forms.get(&other)?;
        let field = match key {
            Alias => FriendlyName,
            FriendlyName => Alias,
            LeName => Name,
            Name if !Name.supports(other, &source.device) => LeName,
            _ => key,
        };
        if !field.supports(other, &source.device) {
            return None;
        }
        let value = source.value(field, cx)?;
        if self.forms[&self.side].value(key, cx) == Some(value) {
            return None;
        }
        key.normalize(value).ok()?;
        Some(value)
    }
}

impl Dashboard {
    pub(super) fn open_settings(&mut self, item: Row, side: Direction, cx: &mut Context<Self>) {
        let (device, pair) = self.entry(item);
        let mut forms = BTreeMap::new();
        for os in [Direction::ToWindows, Direction::ToLinux] {
            let device = match (pair, os, item) {
                (Some(p), Direction::ToWindows, _) => p.windows.clone(),
                (Some(p), Direction::ToLinux, _) => p.linux.clone(),
                (None, Direction::ToLinux, Row::Linux(_))
                | (None, Direction::ToWindows, Row::Windows(_)) => device.clone(),
                _ if self.queue.adding(device.id, os) => {
                    match self.report.editable(&self.queue, device.id, os) {
                        Ok(preview) => preview.clone(),
                        Err(_) => continue,
                    }
                }
                _ => continue,
            };
            let fixed =
                if os == Direction::ToWindows && self.report.read_only.is_some() {
                    Some("Windows is read-only. Reopen with writes enabled.".to_owned())
                } else if self.queue.actions.iter().any(|a| {
                    a.id == device.id && a.target == os && a.operation == crate::Operation::Remove
                }) {
                    Some("Choose Keep before editing this pairing.".into())
                } else {
                    None
                };
            // A queued sync or addition copies the keys of the other system.
            let sealed = fixed.clone().or_else(|| {
                self.queue
                    .touches(device.id)
                    .then(|| "Remove this device’s queued sync or addition to edit its keys.".into())
            });
            let locked = fixed.or_else(|| device.settings.unavailable.clone());
            forms.insert(os, Form::new(device, os, &self.queue, locked, sealed, cx));
        }
        if !forms.contains_key(&side) {
            return;
        }
        self.navigate(Page::Advanced(item));
        self.editor = Some(Editor { side, forms });
    }

    pub(super) fn has_unqueued_edits(&self, cx: &Context<Self>) -> bool {
        // Editing rebuilds this device's preferences at the end of the
        // selection. Ignore ordering, but protect invalid drafts as well.
        self.editor.is_some()
            && !self.draft(cx).is_ok_and(|plan| {
                plan.settings.len() == self.queue.settings.len()
                    && plan.settings.iter().all(|item| self.queue.settings.contains(item))
            })
    }

    fn draft(&self, cx: &Context<Self>) -> Result<Selection> {
        let editor = self.editor.as_ref().expect("editor page");
        let mut plan = self.queue.clone();
        for (&side, form) in &editor.forms {
            plan.settings
                .retain(|e| e.target != side || e.id != form.device.id || form.frozen(e.field));
            for key in Setting::ALL {
                if form.frozen(key) || !key.supports(side, &form.device) {
                    continue;
                }
                let value = form.value(key, cx);
                if value == form.old(key) || (value.is_none() && form.old(key) == Some("")) {
                    continue;
                }
                plan.stage_setting(&form.device, side, key, value)
                    .map_err(|e| anyhow::anyhow!("{} · {}  {e}", side.target(), key.label()))?;
            }
        }
        self.report.validate_settings(&plan)?;
        self.extras.check_addresses(&plan)?;
        Ok(plan)
    }

    pub(super) fn edit_preference(&mut self, action: Edit, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_mut() else { return };
        let can_switch = matches!(action, Edit::Side(side) if editor.forms.contains_key(&side));
        if let Edit::Copy(key) = action {
            if let Some(value) = editor.counterpart(key, cx).map(str::to_owned)
                && let Some(form) = editor.forms.get_mut(&editor.side)
            {
                form.put(key, Some(value), cx);
                self.motion.tap(editor.side);
            }
            return;
        }
        let Some(form) = editor.forms.get_mut(&editor.side) else { return };
        match action {
            Edit::Side(side) if can_switch => {
                self.motion.tap(side);
                if editor.side != side {
                    self.page_opened = std::time::Instant::now();
                    editor.side = side;
                    self.scroll = ScrollHandle::new();
                }
            }
            Edit::Side(_) | Edit::Copy(_) => {}
            Edit::Queue => match self.draft(cx) {
                Ok(plan) => {
                    self.queue = plan;
                    self.navigate(Page::Devices);
                }
                Err(error) => self.notice(error),
            },
            Edit::Expand(group) => {
                if !form.expanded.remove(&group) {
                    form.expanded.insert(group);
                } else if group == Group::Keys {
                    form.revealed = false;
                }
            }
            Edit::Reveal => form.revealed = !form.revealed,
            Edit::Revert(Bearer) | Edit::Default(Bearer) | Edit::Choose(Bearer, _) => {
                let value = match action {
                    Edit::Revert(_) => form.old(Bearer),
                    Edit::Choose(_, v) => Some(v),
                    _ => None,
                }
                .map(str::to_owned);
                if value.as_deref() != Some("last-used") {
                    form.put(LastBearer, form.old(LastBearer).map(str::to_owned), cx);
                }
                form.put(Bearer, value, cx);
            }
            Edit::Choose(LastBearer, value) => {
                form.put(Bearer, Some("last-used".into()), cx);
                form.put(LastBearer, Some(value.into()), cx);
            }
            Edit::Revert(key) => form.put(key, form.old(key).map(str::to_owned), cx),
            Edit::Default(key) => form.put(key, None, cx),
            Edit::Choose(key, value) => form.put(key, Some(value.into()), cx),
            Edit::Toggle(key) => {
                let yes = form.value(key, cx) != Some("true");
                let value = if !yes && form.old(key).is_none() && key != Wake {
                    None
                } else {
                    Some(yes.to_string())
                };
                form.put(key, value, cx);
            }
            Edit::Step(key, delta) => {
                if let Control::Number(min, max) = key.control() {
                    let value =
                        form.value(key, cx).and_then(|s| key.normalize(s).ok()?.parse::<u32>().ok());
                    let next = value.map_or(min, |n| n.saturating_add_signed(delta).clamp(min, max));
                    form.put(key, Some(next.to_string()), cx);
                }
            }
            Edit::Timing(set) => {
                for (key, value) in Setting::TIMING.into_iter().zip(["12", "24", "0", "200"]) {
                    form.put(key, set.then(|| value.into()), cx);
                }
            }
            Edit::HardwareReset => {
                for key in Setting::HARDWARE {
                    form.put(key, None, cx);
                }
            }
        }
    }

    fn switch(&self, key: Setting, value: Option<&str>, cx: &Context<Self>) -> impl IntoElement {
        let on = value == Some("true");
        self.hit(("switch", key as usize), key.label(), Action::Edit(Edit::Toggle(key)), cx)
            .role(Role::Switch)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .px(px(7.))
            .h(px(36.))
            .gap(px(10.))
            .child(self.subtle(if key == Wake && value.is_none() {
                "Auto"
            } else if on {
                "On"
            } else {
                "Off"
            }))
            .child(self.toggle(("switch-knob", key as usize), on))
    }

    fn stepper(&self, key: Setting, delta: i32, cx: &Context<Self>) -> impl IntoElement {
        let up = delta > 0;
        self.hit(
            (if up { "up" } else { "down" }, key as usize),
            format!("{} {}", if up { "Increase" } else { "Decrease" }, key.label()),
            Action::Edit(Edit::Step(key, delta)),
            cx,
        )
        .w(px(29.))
        .h(px(34.))
        .justify_center()
        .child(if up { Glyph::Plus } else { Glyph::Minus }.draw(15., self.palette.ink))
    }
    fn setting_line(&self, form: &Form, key: Setting, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let compact = self.compact;
        let value = form.value(key, cx);
        let changed = value != form.old(key);
        let editor = self.editor.as_ref().expect("editor page");
        let label = column()
            .flex_1()
            .min_w(px(0.))
            .gap(px(2.))
            .child(
                row()
                    .id(("field-help", key as usize))
                    .tooltip(move |_, cx| cx.new(|_| Tip(key.hint().into())).into())
                    .gap(px(7.))
                    .child(strong(key.label()).text_size(px(14.)))
                    .when(changed, |el| el.child(div().size(px(6.)).rounded_full().bg(p.accent))),
            )
            .when_some(
                value
                    .filter(|_| {
                        matches!(
                            key,
                            Class
                                | Appearance
                                | Product
                                | Version
                                | Vendor
                                | MinInterval
                                | MaxInterval
                                | Timeout
                        ) && !form.frozen(key)
                    })
                    .and_then(|v| key.normalize(v).ok()),
                |el, v| {
                    let formatted = key.display(Some(&v));
                    let units = formatted.split_once(" · ").map_or(formatted.as_str(), |(_, ms)| ms);
                    el.child(self.data(units.to_owned()))
                },
            );
        let mut controls = row().flex_none().gap(px(4.)).justify_end();
        let hidden = key.is_secret() && !form.revealed;
        if form.frozen(key) {
            controls = controls.child(match value.filter(|_| key.is_secret() && !hidden) {
                Some(secret) => self.data(secret.to_owned()),
                None => self.subtle(key.display(value)).max_w(px(200.)).truncate(),
            });
        } else {
            if let Some(source) = editor.counterpart(key, cx) {
                let source = if key.is_secret() { key.display(Some(source)) } else { source.into() };
                let tip = format!("Use {} · {source}", editor.side.reverse().target());
                controls = controls.child(
                    self.hit(("copy", key as usize), tip.clone(), Action::Edit(Edit::Copy(key)), cx)
                        .size(px(28.))
                        .justify_center()
                        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                        .child(Glyph::Copy.draw(16., p.accent)),
                );
            }
            match key.control() {
                Control::Switch => controls = controls.child(self.switch(key, value, cx)),
                Control::Choice(options) => {
                    let mut choices = row().rounded(px(9.)).p(px(3.)).bg(p.hover);
                    for (index, &(option, label)) in options.iter().enumerate() {
                        let active = value == Some(option)
                            || (key == Bearer && value.is_none() && option == "last-used");
                        choices = choices.child(
                            self.button(
                                ("option", key as usize * 8 + index),
                                label,
                                Action::Edit(Edit::Choose(key, option)),
                                cx,
                            )
                            .h(px(29.))
                            .px(px(if compact { 6. } else { 10. }))
                            .rounded(px(6.))
                            .role(Role::RadioButton)
                            .aria_toggled(if active { Toggled::True } else { Toggled::False })
                            .text_size(px(13.))
                            .when(!active, |el| el.hover(|s| s.bg(p.line)))
                            .when(active, |el| el.bg(p.tile).text_color(p.accent).shadow_sm())
                            .child(label),
                        );
                    }
                    controls = controls.child(choices);
                }
                Control::Text | Control::Number(..) | Control::Key => {
                    let numeric = matches!(key.control(), Control::Number(..));
                    let secret = key.is_secret();
                    let field = div()
                        .w(px(if numeric {
                            112.
                        } else if compact {
                            201.
                        } else if secret {
                            336.
                        } else {
                            248.
                        }))
                        .when(numeric || secret || key == DeviceAddress, |el| {
                            el.font_family("monospace")
                        });
                    controls = controls
                        .when(numeric, |el| el.child(self.stepper(key, -1, cx)))
                        .child(if hidden {
                            // Stands in for the input, so nothing shifts on reveal.
                            field.child(
                                row()
                                    .h(px(36.))
                                    .px(px(10.))
                                    .gap(px(8.))
                                    .rounded(px(8.))
                                    .bg(p.hover)
                                    .text_size(px(14.))
                                    .text_color(p.muted)
                                    .child(Glyph::Lock.draw(14., p.muted))
                                    .child(key.display(value)),
                            )
                        } else {
                            field.child(form.fields[&key].clone())
                        })
                        .when(numeric, |el| el.child(self.stepper(key, 1, cx)));
                }
            }
            controls = controls.child(
                row()
                    .w(px(28.))
                    .justify_center()
                    .when(changed, |el| {
                        el.child(
                            self.hit(
                                ("revert", key as usize),
                                format!("Revert {}", key.label()),
                                Action::Edit(Edit::Revert(key)),
                                cx,
                            )
                            .size(px(28.))
                            .justify_center()
                            .tooltip(|_, cx| cx.new(|_| Tip("Undo edit".into())).into())
                            .child(Glyph::Undo.draw(16., p.accent)),
                        )
                    })
                    .when(
                        !changed
                            && value.is_some()
                            && (!key.is_key() || key.optional_key())
                            && !Setting::LOCATION.contains(&key)
                            && !Setting::TIMING.contains(&key)
                            && !Setting::HARDWARE.contains(&key),
                        |el| {
                            el.child(
                                self.hit(
                                    ("default", key as usize),
                                    format!("Reset {} to default", key.label()),
                                    Action::Edit(Edit::Default(key)),
                                    cx,
                                )
                                .size(px(28.))
                                .justify_center()
                                .tooltip(move |_, cx| {
                                    let tip = if key.is_key() { "Remove" } else { "Reset to default" };
                                    cx.new(|_| Tip(tip.into())).into()
                                })
                                .child(Glyph::Close.draw(14., p.muted)),
                            )
                        },
                    ),
            );
        }
        let mut line = column()
            .w_full()
            .flex_none()
            .py(px(if compact { 5. } else { 7. }))
            .px(px(4.))
            .gap(px(5.))
            .border_t_1()
            .border_color(p.line);
        line = line.child(row().gap(px(8.)).min_h(px(36.)).child(label).child(controls));
        if key == Icon && !form.frozen(key) {
            let mut icons = row().justify_end().gap(px(6.)).pr(px(32.));
            for (i, (name, icon)) in Glyph::PRESETS.into_iter().enumerate() {
                icons = icons.child(
                    self.hit(("pick-icon", i), name, Action::Edit(Edit::Choose(Icon, name)), cx)
                        .size(px(if compact { 35. } else { 42. }))
                        .justify_center()
                        .tooltip(move |_, cx| cx.new(|_| Tip(name.into())).into())
                        .role(Role::RadioButton)
                        .aria_toggled(if value == Some(name) { Toggled::True } else { Toggled::False })
                        .when(value == Some(name), |el| el.border_color(p.accent).bg(p.tint))
                        .child(self.art.hardware(icon, 30., p.accent)),
                );
            }
            line = line.child(icons);
        }
        line
    }

    fn group_header(
        &self,
        form: &Form,
        group: Group,
        title: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let open = form.expanded.contains(&group);
        let icon = if open { Glyph::Down } else { Glyph::More };
        let symbol = match group {
            Group::Identity => Glyph::Tag,
            Group::Timing => Glyph::Clock,
            Group::Hardware => Glyph::Chip,
            Group::Keys => Glyph::Lock,
            Group::Details => Glyph::Bluetooth,
        };
        self.hit(("section", group as usize), title, Action::Edit(Edit::Expand(group)), cx)
            .w_full()
            .flex_none()
            .h(px(43.))
            .px(px(10.))
            .mt(px(5.))
            .gap(px(10.))
            .bg(if open { self.palette.tint } else { self.palette.tile })
            .border_color(self.palette.line)
            .child(symbol.draw(17., self.palette.accent))
            .child(strong(title).text_size(px(14.)))
            .child(spacer())
            .child(icon.draw(15., self.palette.ink))
    }

    pub(super) fn settings_page(&self, cx: &Context<Self>) -> Div {
        let Some(editor) = self.editor.as_ref() else { return column() };
        let form = &editor.forms[&editor.side];
        let device = &form.device;
        let p = self.palette;
        let mut tabs = row().p(px(3.)).bg(p.hover).rounded(px(11.)).flex_none();
        for os in [Direction::ToWindows, Direction::ToLinux] {
            if !editor.forms.contains_key(&os) {
                continue;
            }
            let active = os == editor.side;
            let icon = if os == Direction::ToLinux { Glyph::Linux } else { Glyph::Windows };
            let linux = os == Direction::ToLinux;
            let ink = if !active {
                p.muted
            } else if linux {
                rgb(NAVY).into()
            } else {
                gpui::white()
            };
            tabs = tabs.child(
                self.button(("edit-side", os as usize), os.target(), Action::Edit(Edit::Side(os)), cx)
                    .h(px(32.))
                    .px(px(if self.compact { 9. } else { 14. }))
                    .gap(px(7.))
                    .when(!active, |el| el.hover(|s| s.bg(p.line)))
                    .role(Role::RadioButton)
                    .aria_toggled(if active { Toggled::True } else { Toggled::False })
                    .when(active, |el| el.bg(rgb(if linux { GOLD } else { BLUE })).shadow_sm())
                    .text_color(ink)
                    .child(icon.draw(16., ink))
                    .child(strong(os.target()).text_size(px(13.))),
            );
        }
        let header = row()
            .gap(px(12.))
            .py(px(if self.compact { 8. } else { 15. }))
            .flex_none()
            .when(!self.compact, |el| {
                el.child(self.art.hardware(
                    Glyph::for_device(form.value(Icon, cx), &device.name),
                    45.,
                    p.accent,
                ))
            })
            .child(
                column()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(5.))
                    .child(heading(device.label()).truncate().text_size(px(if self.compact {
                        18.
                    } else {
                        23.
                    })))
                    .child(
                        self.subtle(if self.queue.adding(device.id, editor.side) {
                            "New pairing".to_owned()
                        } else if !DeviceAddress.supports(editor.side, device) {
                            device.id.address.to_string()
                        } else {
                            device.transport.label().to_owned()
                        })
                        .truncate(),
                    ),
            )
            .child(tabs);
        let mut body = self.focus_list(self.list("device-settings").pb(px(12.)), cx);
        if let Some(lock) = &form.locked {
            body = body.child(self.subtle(lock.clone()).pb(px(12.)));
        }
        for key in [
            DeviceAddress,
            AddressType,
            Alias,
            FriendlyName,
            Name,
            LeName,
            Trusted,
            Blocked,
            Wake,
            Bearer,
            LastBearer,
        ] {
            if key == LastBearer && form.value(Bearer, cx).is_some_and(|v| v != "last-used") {
                continue;
            }
            if key.supports(editor.side, device) {
                body = body.child(self.setting_line(form, key, cx));
            }
        }
        for (group, title, keys) in [
            (Group::Identity, "Appearance", &[Icon, Class, Appearance][..]),
            (Group::Timing, "Connection timing", &Setting::TIMING[..]),
            (Group::Hardware, "Hardware IDs", &Setting::HARDWARE[..]),
            (Group::Keys, "Pairing keys", &Setting::KEYS[..]),
            (Group::Details, "Pairing details", &[][..]),
        ] {
            let available = |f: &&Setting| f.supports(editor.side, device);
            if group != Group::Details && !keys.iter().any(|k| available(&k)) {
                continue;
            }
            body = body.child(self.group_header(form, group, title, cx));
            if !form.expanded.contains(&group) {
                continue;
            }
            match group {
                Group::Timing if form.locked.is_none() => {
                    body = body.child(
                        row()
                            .py(px(8.))
                            .gap(px(6.))
                            .flex_none()
                            .child(self.text_button(
                                "Use 15–30 ms",
                                Some(Glyph::Plus),
                                Action::Edit(Edit::Timing(true)),
                                cx,
                            ))
                            .child(self.text_button(
                                "System defaults",
                                Some(Glyph::Undo),
                                Action::Edit(Edit::Timing(false)),
                                cx,
                            )),
                    );
                }
                Group::Hardware if form.locked.is_none() => {
                    body = body.child(row().py(px(8.)).flex_none().child(self.text_button(
                        "Reset IDs",
                        Some(Glyph::Undo),
                        Action::Edit(Edit::HardwareReset),
                        cx,
                    )));
                }
                Group::Keys => {
                    let note = form.sealed.clone().filter(|_| form.locked != form.sealed);
                    let caution = "Anyone who sees these keys can connect as this device.";
                    let (label, icon) = if form.revealed {
                        ("Hide keys", Glyph::EyeOff)
                    } else {
                        ("Show keys", Glyph::Eye)
                    };
                    body = body.child(
                        row()
                            .flex_none()
                            .py(px(4.))
                            .pl(px(4.))
                            .gap(px(8.))
                            .child(
                                self.subtle(note.unwrap_or_else(|| caution.into()))
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_color(p.warn),
                            )
                            .child(self.text_button(label, Some(icon), Action::Edit(Edit::Reveal), cx)),
                    );
                }
                Group::Details => {
                    for (name, value) in [("Adapter".to_owned(), device.id.adapter.to_string())]
                        .into_iter()
                        .chain(device.settings.facts.iter().cloned())
                    {
                        body = body.child(
                            row()
                                .flex_none()
                                .h(px(37.))
                                .px(px(7.))
                                .child(self.subtle(name))
                                .child(spacer())
                                .child(self.data(value)),
                        );
                    }
                }
                _ => {}
            }
            for &key in keys.iter().filter(available) {
                body = body.child(self.setting_line(form, key, cx));
            }
        }
        let draft = self.draft(cx);
        let (text, help) = match &draft {
            Err(error) => ("Queue edits".to_owned(), Some(error.to_string())),
            Ok(plan) => {
                let n = plan
                    .settings
                    .iter()
                    .filter(|e| editor.forms.get(&e.target).is_some_and(|f| f.device.id == e.id))
                    .count();
                let was = self
                    .queue
                    .settings
                    .iter()
                    .any(|e| editor.forms.get(&e.target).is_some_and(|f| f.device.id == e.id));
                let label = if n > 0 {
                    format!("Queue {}", count(n, "edit"))
                } else if was {
                    "Clear edits".into()
                } else {
                    "Done".into()
                };
                (label, None)
            }
        };
        column()
            .flex_1()
            .min_h(px(0.))
            .child(header)
            .child(body)
            .when_some(help, |el, msg| el.child(self.subtle(msg).text_color(p.danger).my(px(7.))))
            .child(
                self.bottom()
                    .child(self.text_button("Cancel", Some(Glyph::Back), Action::Back, cx))
                    .child(self.primary(
                        text,
                        Glyph::Check,
                        draft.is_ok().then_some(Action::Edit(Edit::Queue)),
                        cx,
                    )),
            )
    }
}
