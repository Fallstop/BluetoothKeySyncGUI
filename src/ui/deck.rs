//! The hinge carries the same keycaps through the whole session. The labels
//! describe intent before review and results only after the worker finishes.
use crate::Direction;
use gpui::{BoxShadow, Context, Div, Stateful, Window, div, prelude::*, px, rgb};

use super::{
    Action, Dashboard, Icon, Page, chrome,
    controls::{Tip, column, legend, row, spacer, strong},
    pages::count,
    theme::{GOLD, gradient},
};

// Keep the hint outside the moving mechanism, even when the pointer
// enters at the far edge of the switch.
struct DirectionTip {
    tip: Tip,
    folded: bool,
}

impl Render for DirectionTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tip = self.tip.bubble();
        if self.folded { div().pt(px(20.)).child(tip) } else { div().pl(px(64.)).child(tip) }
    }
}

impl Dashboard {
    fn terminal(&self, windows: bool) -> Div {
        let (label, icon, color) = if windows {
            ("Windows", Icon::Windows, rgb(0xb0ccff))
        } else {
            ("Linux", Icon::Linux, rgb(GOLD))
        };
        let os = if windows { Direction::ToWindows } else { Direction::ToLinux };
        let targets = self.motion.targets;
        let changes = if windows { targets.windows } else { targets.linux };
        let status = if self.pin.is_some() {
            if windows { String::new() } else { "Pairing".into() }
        } else if self.pending.is_some() {
            "Checking".into()
        } else {
            match self.page {
                Page::Drives | Page::Unlock if windows => {
                    match self.chosen.and_then(|i| self.drives.get(i)) {
                        None => "Choose drive",
                        Some(d) if d.locked() => "Locked",
                        Some(d) if !self.allow_writes || !d.supports_updates() => "Read-only",
                        Some(_) => "Selected",
                    }
                    .into()
                }
                Page::Drives | Page::Unlock => {
                    self.paired.map_or_else(|| "This PC".into(), |n| format!("{n} paired"))
                }
                Page::Configuration(_) => self.config.as_ref().map_or_else(String::new, |sheet| {
                    let (selected, total) = sheet.totals(os);
                    if total == 0 { "—".into() } else { format!("{selected} / {total}") }
                }),
                Page::Advanced(_) => self.editor.as_ref().map_or_else(String::new, |editor| {
                    if !editor.available(os) {
                        "—"
                    } else if windows && self.report.read_only.is_some() {
                        "Read-only"
                    } else if editor.side() == os {
                        "Editing"
                    } else {
                        "Edit"
                    }
                    .into()
                }),
                Page::Complete if !self.outcome.errors.is_empty() => "Check result".into(),
                Page::Complete if changes > 0 => {
                    if self.restored { "Restored" } else { "Complete" }.into()
                }
                Page::Complete => "Unchanged".into(),
                Page::Undo => if changes > 0 { "Restore" } else { "Keep" }.into(),
                _ if windows && self.report.read_only.is_some() => "Read-only".into(),
                _ if self.extras.export.is_some() && targets.total() == 0 => "Unchanged".into(),
                _ if targets.total() > 0 && (self.managing() || targets.mixed()) => {
                    if changes > 0 {
                        count(changes, "change")
                    } else {
                        "Keep".into()
                    }
                }
                _ if windows == self.motion.reverse => "Update".into(),
                _ => "Keep".into(),
            }
        };
        row()
            .w_full()
            .h(px(33.))
            .flex_none()
            .gap(px(8.))
            .child(icon.draw(if windows { 16. } else { 19. }, color.into()))
            .child(strong(label).text_size(px(15.)).text_color(gpui::white()))
            .child(spacer())
            .child(legend(status.to_uppercase(), color.into()))
    }

    fn direction_control(&self, cx: &Context<Self>) -> Stateful<Div> {
        let (label, tip) = if self.report.read_only.is_some() {
            ("Windows read-only", "Why is Windows read-only?")
        } else {
            ("Switch direction", "Switch direction  ·  D")
        };
        let folded = self.layout.folded;
        self.button("direction", label, Action::Switch, cx)
            .tooltip(move |_, cx| cx.new(|_| DirectionTip { tip: Tip(tip.into()), folded }).into())
            .tooltip_show_delay(std::time::Duration::from_millis(800))
            .flex_none()
            .focus_visible(|s| s.border_color(rgb(GOLD)))
    }

    fn direction_button(&self, diameter: f32, cx: &Context<Self>) -> Stateful<Div> {
        let locked = self.report.read_only.is_some();
        let ink = rgb(0x252c89).into();
        let symbol = if locked {
            Icon::Lock.draw(diameter * 0.46, ink)
        } else {
            self.motion.switch_icon(diameter * 0.5, ink)
        };
        let face = row()
            .id("dial-face")
            .size(px(diameter - 12.))
            .rounded_full()
            .justify_center()
            .relative()
            .top(px(-1.5))
            .bg(gradient(0xffffff, 0xd1dcff))
            .border_1()
            .border_color(gpui::white())
            .shadow(vec![
                BoxShadow::new(px(0.), px(3.), rgb(0x828eda).into()),
                BoxShadow::new(px(0.), px(5.), rgb(0x080f42).into()),
            ])
            .group_hover("direction", |s| s.bg(gradient(0xffffff, 0xe7edff)))
            .group_active("direction", |s| {
                s.top(px(1.)).shadow(vec![BoxShadow::new(px(0.), px(1.), rgb(0x828eda).into())])
            })
            .child(symbol);
        self.direction_control(cx)
            .group("direction")
            .size(px(diameter))
            .rounded_full()
            .justify_center()
            .border_2()
            .border_color(rgb(0x5364c8))
            .bg(rgb(0x101752))
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), rgb(0x0b103d).into()).inset(),
                BoxShadow::new(px(0.), px(2.), gpui::black().opacity(0.2)).blur_radius(px(5.)),
            ])
            .hover(|s| s.border_color(rgb(0xa5baff)))
            .on_hover(cx.listener(move |this, &hover, _, cx| {
                this.hover_direction = hover && !locked;
                cx.notify();
            }))
            .child(face)
    }

    pub(super) fn folded_direction(&self, cx: &Context<Self>) -> Stateful<Div> {
        let icon = if self.report.read_only.is_some() {
            Icon::Lock
        } else if self.motion.targets.mixed() {
            Icon::Swap
        } else if self.motion.reverse {
            Icon::Left
        } else {
            Icon::Right
        };
        self.direction_control(cx)
            .h(px(36.))
            .px(px(11.))
            .gap(px(8.))
            .bg(rgb(0x1e2589))
            .hover(|s| s.bg(rgb(0x151d79)))
            .child(Icon::Windows.draw(16., rgb(0xb4cdff).into()))
            .child(icon.draw(19., gpui::white()))
            .child(Icon::Linux.draw(19., rgb(GOLD).into()))
    }

    // Keep a separate hit area for the switch, including while the caps
    // are moving. Its position shares the canvas's exact vertical centre.
    fn surface(&self, diameter: f32, cx: &Context<Self>) -> Div {
        let interactive = !self.help && self.pending.is_none();
        let switch = interactive && self.page == Page::Devices;
        let keycaps = interactive
            && matches!(self.page, Page::Devices | Page::Configuration(_) | Page::Advanced(_));
        column()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .when(keycaps, |el| el.child(self.keycap_target(!self.motion.reverse, cx)))
            .when(switch, |el| el.child(self.direction_button(diameter, cx)))
            .when(!switch, |el| {
                el.child(
                    row()
                        .size(px(diameter - 8.))
                        .flex_none()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(0x5566c2))
                        .bg(rgb(0x1a2368))
                        .child(self.motion.indicator(diameter * 0.42)),
                )
            })
            .when(keycaps, |el| el.child(self.keycap_target(self.motion.reverse, cx)))
    }

    pub(super) fn deck(&self, window: &Window, cx: &Context<Self>) -> Div {
        let panel = self.layout.deck();
        if self.layout.folded {
            return panel.px(px(14.)).child(self.header(window, cx));
        }
        let short = self.layout.stage_height() < 600.;
        let diameter = if short { 52. } else { 64. };
        let vents = row().gap(px(4.)).children((0..5).map(|_| {
            div().h(px(16.)).w(px(4.)).rounded_full().bg(rgb(0x2a33ab)).shadow(vec![
                BoxShadow::new(px(0.), px(1.), rgb(0x838aff).into()),
                BoxShadow::new(px(0.), px(1.5), rgb(0x1b237a).into()).inset(),
            ])
        }));
        let header = row()
            .h(px(if short { 68. } else { 90. }))
            .pt(px(if short { 0. } else { 6. }))
            .pr(px(3.))
            .flex_none()
            .child(self.brand())
            .child(chrome::grip(vents));
        let reverse = self.motion.reverse;
        let display = column()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .bg(gradient(0x18226b, 0x252787))
            .rounded(px(21.))
            .border_1()
            .border_color(rgb(0x121760))
            .px(px(14.))
            .py(px(if short { 7. } else { 13. }))
            .shadow(vec![
                BoxShadow::new(px(0.), px(4.), gpui::black().opacity(0.38)).inset().blur_radius(px(8.)),
                BoxShadow::new(px(0.), px(2.), rgb(0x818aff).into()),
            ])
            .child(self.terminal(!reverse))
            .child(self.motion.drawing(&self.art, diameter))
            .child(self.terminal(reverse))
            .child(self.surface(diameter, cx));
        panel.px(px(17.)).pb(px(20.)).child(header).child(display)
    }
}
