//! The form is a local draft across both tabs. Only the footer merges it into
//! the same selection used by device rows, final review and the worker.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use gpui::{
    AnimationExt, Context, Div, Entity, Role, ScrollHandle, SpringAnimation, SpringConfig,
    SpringPlayback, Toggled, div, prelude::*, px,
};

use super::{
    Action, Dashboard, Icon as Glyph, Page, Row,
    controls::{column, heading, row, spacer, strong},
    input::{Changed, Input},
    pages::count,
};
use crate::{Control, Device, Direction, Selection, Setting, Setting::*, Values};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Group {
    Identity,
    Timing,
    Hardware,
    Details,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Edit {
    Side(Direction),
    Toggle(Setting),
    Choose(Setting, &'static str),
    Step(Setting, i32),
    Revert(Setting),
    Default(Setting),
    Expand(Group),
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
}

impl Form {
    fn new(
        device: Device,
        side: Direction,
        queue: &Selection,
        locked: Option<String>,
        cx: &mut Context<Dashboard>,
    ) -> Self {
        let values = device.settings.edited(&queue.settings, device.id, side);
        let mut fields = BTreeMap::new();
        if locked.is_none() {
            for key in Setting::ALL {
                if !key.supports(side, &device)
                    || !matches!(key.control(), Control::Text | Control::Number(..))
                {
                    continue;
                }
                let text = values.get(&key).map(String::as_str).unwrap_or_default();
                let input = cx.new(|cx| Input::new(key.label(), text, cx));
                cx.subscribe(&input, |_, _, _: &Changed, cx| cx.notify()).detach();
                fields.insert(key, input);
            }
        }
        Self { device, values, fields, expanded: BTreeSet::new(), locked }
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
        if self.locked.is_some() {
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
            let locked = if os == Direction::ToWindows && self.report.read_only.is_some() {
                Some("Windows is read-only. Reopen the drive with writes allowed to edit.".into())
            } else if self
                .queue
                .actions
                .iter()
                .any(|a| a.id == device.id && a.target == os && a.operation == crate::Operation::Remove)
            {
                Some("Queued for removal. Choose Keep in device details to edit this pairing.".into())
            } else {
                device.settings.unavailable.clone()
            };
            forms.insert(os, Form::new(device, os, &self.queue, locked, cx));
        }
        if !forms.contains_key(&side) {
            return;
        }
        self.navigate(Page::Advanced(item));
        self.editor = Some(Editor { side, forms });
    }

    fn draft(&self, cx: &Context<Self>) -> Result<Selection> {
        let editor = self.editor.as_ref().expect("editor page");
        let mut plan = self.queue.clone();
        for (&side, form) in &editor.forms {
            if form.locked.is_some() {
                continue;
            }
            plan.settings.retain(|e| e.target != side || e.id != form.device.id);
            for key in Setting::ALL {
                if !key.supports(side, &form.device) {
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
        Ok(plan)
    }

    pub(super) fn edit_preference(&mut self, action: Edit, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_mut() else { return };
        let can_switch = matches!(action, Edit::Side(side) if editor.forms.contains_key(&side));
        let Some(form) = editor.forms.get_mut(&editor.side) else { return };
        match action {
            Edit::Side(side) if can_switch => {
                editor.side = side;
                self.scroll = ScrollHandle::new();
            }
            Edit::Side(_) => {}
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
                }
            }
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
        let p = self.palette;
        let on = value == Some("true");
        let spring = SpringAnimation::new(SpringConfig::new(430., 34., 1.))
            .to(u8::from(on) as f32)
            .playback(if self.reduced { SpringPlayback::Completed } else { SpringPlayback::Running });
        let thumb = div()
            .relative()
            .size(px(15.))
            .rounded_full()
            .bg(if on { p.paper } else { p.ink })
            .with_spring(("switch-knob", key as usize), spring, |knob, t| {
                knob.left(px(17. * t.clamp(0., 1.)))
            });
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
            .child(
                row()
                    .w(px(40.))
                    .h(px(23.))
                    .px(px(4.))
                    .bg(if on { p.ink } else { p.line })
                    .rounded_full()
                    .child(thumb),
            )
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
        .text_size(px(19.))
        .child(if up { "+" } else { "−" })
    }
    fn setting_line(&self, form: &Form, key: Setting, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let compact = self.compact;
        let value = form.value(key, cx);
        let changed = value != form.old(key);
        let label = column()
            .flex_1()
            .min_w(px(0.))
            .gap(px(2.))
            .child(
                row()
                    .gap(px(7.))
                    .child(strong(key.label()).text_size(px(14.)))
                    .when(changed, |el| el.child(div().size(px(5.)).rounded_full().bg(p.ink))),
            )
            .child(self.subtle(key.hint()));
        let mut controls = row().flex_none().gap(px(4.)).justify_end();
        if form.locked.is_some() {
            controls = controls.child(self.subtle(key.display(value)).max_w(px(200.)).truncate());
        } else {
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
                            .text_size(px(13.))
                            .when(!active, |el| el.hover(|s| s.bg(p.line)))
                            .when(active, |el| {
                                el.bg(p.ink).text_color(p.paper).hover(|s| s.bg(p.active))
                            })
                            .child(label),
                        );
                    }
                    controls = controls.child(choices);
                }
                Control::Text | Control::Number(..) => {
                    let numeric = matches!(key.control(), Control::Number(..));
                    controls = controls
                        .when(numeric, |el| el.child(self.stepper(key, -1, cx)))
                        .child(
                            div()
                                .w(px(if numeric {
                                    112.
                                } else if compact {
                                    164.
                                } else {
                                    248.
                                }))
                                .child(form.fields[&key].clone()),
                        )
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
                            .child(Glyph::Undo.draw(15., p.ink)),
                        )
                    })
                    .when(
                        !changed
                            && value.is_some()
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
                                .child(Glyph::Close.draw(14., p.muted)),
                            )
                        },
                    ),
            );
        }
        let mut line = column()
            .w_full()
            .flex_none()
            .py(px(11.))
            .px(px(4.))
            .gap(px(5.))
            .border_t_1()
            .border_color(p.line);
        if key == Bearer || (compact && matches!(key.control(), Control::Text)) {
            line = line.child(label.flex_none()).child(controls.justify_start());
        } else {
            line = line.child(row().gap(px(12.)).child(label).child(controls));
        }
        if matches!(
            key,
            Class | Appearance | Product | Version | Vendor | MinInterval | MaxInterval | Timeout
        ) && let Some(v) = value
        {
            line = line.child(self.data(key.display(Some(v))));
        }
        if key == Icon && form.locked.is_none() {
            let mut icons = row().gap(px(6.));
            for (i, (name, icon)) in Glyph::PRESETS.into_iter().enumerate() {
                icons = icons.child(
                    self.hit(("pick-icon", i), name, Action::Edit(Edit::Choose(Icon, name)), cx)
                        .size(px(33.))
                        .justify_center()
                        .when(value == Some(name), |el| el.border_color(p.ink))
                        .child(icon.draw(18., p.ink)),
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
        let icon = if open { Glyph::Minus } else { Glyph::Plus };
        self.hit(("section", group as usize), title, Action::Edit(Edit::Expand(group)), cx)
            .w_full()
            .flex_none()
            .h(px(46.))
            .px(px(10.))
            .mt(px(5.))
            .bg(self.palette.hover)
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
            tabs = tabs.child(
                self.button(("edit-side", os as usize), os.target(), Action::Edit(Edit::Side(os)), cx)
                    .h(px(32.))
                    .px(px(if self.compact { 9. } else { 14. }))
                    .gap(px(7.))
                    .when(!active, |el| el.hover(|s| s.bg(p.line)))
                    .when(active, |el| el.bg(p.ink).text_color(p.paper).hover(|s| s.bg(p.active)))
                    .child(icon.draw(16., if active { p.paper } else { p.ink }))
                    .child(strong(os.target()).text_size(px(13.))),
            );
        }
        let header = row()
            .gap(px(12.))
            .py(px(if self.compact { 8. } else { 15. }))
            .flex_none()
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
                    .child(self.data(format!(
                        "{} · {}",
                        if self.queue.adding(device.id, editor.side) {
                            "New pairing"
                        } else {
                            device.transport.label()
                        },
                        device.id.address
                    ))),
            )
            .child(tabs);
        let mut body = self.list("device-settings").pb(px(12.));
        if let Some(lock) = &form.locked {
            body = body.child(self.subtle(lock.clone()).pb(px(12.)));
        }
        for key in [Alias, Name, LeName, FriendlyName, Trusted, Blocked, Wake, Bearer, LastBearer] {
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
                Group::Details => {
                    for (name, value) in [
                        ("Adapter".to_owned(), device.id.adapter.to_string()),
                        ("Address".into(), device.id.address.to_string()),
                    ]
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
                    body = body.child(
                        self.subtle("Bluetooth manages pairing keys and negotiated security.")
                            .my(px(8.)),
                    );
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
            .when_some(help, |el, msg| el.child(self.subtle(msg).my(px(7.))))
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
