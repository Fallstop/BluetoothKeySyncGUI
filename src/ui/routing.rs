//! Every gesture ends in an existing queue operation. A drop never toggles
//! something off or converts an address suggestion into a confirmed match.
use super::{
    Action, Dashboard, Icon, Page,
    advanced::Edit,
    config::FileAction,
    controls::{Tip, row, strong},
    theme::{BLUE, GOLD, NAVY},
};
use crate::{DeviceAction, Direction, Link, Operation};
use gpui::{
    AnimationExt, AnyElement, BoxShadow, Context, Div, Hsla, Pixels, Point, Render, Role,
    SpringAnimation, SpringConfig, SpringPlayback, Toggled, Window, div, prelude::*, px, rgb,
};

#[derive(Clone, Copy)]
pub(super) enum Transfer {
    Pair(Link),
    Add(DeviceAction),
}

impl Transfer {
    fn allowed(self, target: Direction, read_only: bool) -> bool {
        if target == Direction::ToWindows && read_only {
            return false;
        }
        match self {
            Self::Pair(link) => !link.moves_address(),
            Self::Add(action) => action.operation == Operation::Add && action.target == target,
        }
    }
}

#[derive(Clone)]
pub(super) struct Drag {
    pub transfer: Transfer,
    pub label: String,
    pub icon: Icon,
}

pub(super) struct Preview {
    drag: Drag,
    offset: Point<Pixels>,
}

impl Drag {
    pub fn preview(&self, offset: Point<Pixels>) -> Preview {
        Preview { drag: self.clone(), offset }
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Keep the key visible under the pointer even when the user picked up
        // a row by its far end. Nothing is exported to another application.
        row().pl(self.offset.x + px(12.)).pt(self.offset.y + px(13.)).child(
            row()
                .px(px(12.))
                .h(px(40.))
                .gap(px(9.))
                .rounded(px(10.))
                .bg(rgb(NAVY))
                .border_1()
                .border_color(rgb(0x818df7))
                .text_color(gpui::white())
                .font_family("DM Sans")
                .text_size(px(14.))
                .shadow_md()
                .child(self.drag.icon.draw(21., rgb(GOLD).into()))
                .child(strong(self.drag.label.clone()).max_w(px(180.)).truncate()),
        )
    }
}

impl Dashboard {
    pub(super) fn keycap_target(&self, windows: bool, cx: &Context<Self>) -> AnyElement {
        let read_only = self.report.read_only.is_some();
        let os = if windows { Direction::ToWindows } else { Direction::ToLinux };
        let accent: gpui::Hsla = rgb(if windows { 0xafccff } else { GOLD }).into();
        let (label, action) = match self.page {
            Page::Advanced(_) if self.editor.as_ref().is_some_and(|e| e.available(os)) => {
                (format!("{} settings", os.target()), Action::Edit(Edit::Side(os)))
            }
            Page::Configuration(_) if self.config.as_ref().is_some_and(|s| s.totals(os).1 > 0) => {
                (format!("Toggle all {} records", os.target()), Action::Config(FileAction::Column(os)))
            }
            Page::Devices => {
                let label = if windows && read_only {
                    "Why is Windows read-only?".to_owned()
                } else {
                    format!("Update {}", os.target())
                };
                (label, Action::SetTarget(os))
            }
            _ => return div().flex_1().w_full().into_any_element(),
        };
        self.button(("keycap", windows as usize), label.clone(), action, cx)
            .tooltip(move |_, cx| cx.new(|_| Tip(label.clone().into())).into())
            .hover(move |s| s.bg(accent.opacity(0.07)))
            .focus_visible(move |s| s.border_color(accent))
            .active(move |s| s.bg(accent.opacity(0.12)))
            .flex_1()
            .w_full()
            .rounded(px(16.))
            .border_2()
            .border_color(gpui::transparent_black())
            .drag_over::<Drag>(move |style, drag, _, _| {
                if drag.transfer.allowed(os, read_only) {
                    style.bg(accent.opacity(0.16)).border_color(accent)
                } else {
                    style.bg(gpui::black().opacity(0.2)).border_color(rgb(0xff9481))
                }
            })
            .on_drop(cx.listener(move |this, drag: &Drag, window, cx| {
                if this.page != Page::Devices || this.help || this.pending.is_some() {
                    return;
                }
                if !drag.transfer.allowed(os, this.report.read_only.is_some()) {
                    this.notice(if windows && read_only {
                        "Windows is read-only."
                    } else {
                        "Drop on the system missing this device."
                    });
                    cx.notify();
                    return;
                }
                let action = match drag.transfer {
                    Transfer::Pair(link) => Action::Route(link, os),
                    Transfer::Add(action) if !this.queue.actions.contains(&action) => {
                        Action::Stage(action)
                    }
                    _ => return,
                };
                this.act(action, window, cx);
            }))
            .into_any_element()
    }

    fn segment_width(&self) -> f32 {
        if self.compact { 92. } else { 105. }
    }

    // One shared footprint for two choices, a fixed destination or a status.
    fn action_track(&self) -> Div {
        let p = self.palette;
        row()
            .relative()
            .flex_none()
            .w(px(self.segment_width() * 2. + 6.))
            .h(px(36.))
            .p(px(3.))
            .rounded(px(11.))
            .bg(p.hover)
            .shadow(vec![BoxShadow::new(px(0.), px(1.), p.line).inset()])
    }

    pub(super) fn row_status(&self, icon: Icon, label: &'static str, ink: Hsla) -> Div {
        self.action_track()
            .justify_center()
            .gap(px(7.))
            .bg(ink.opacity(if self.palette.dark { 0.09 } else { 0.065 }))
            .shadow_none()
            .child(icon.draw(16., ink))
            .child(strong(label).text_size(px(13.)).text_color(ink))
    }

    pub(super) fn single_target(
        &self,
        target: Direction,
        icon: Icon,
        label: &'static str,
        selected: bool,
    ) -> Div {
        let p = self.palette;
        let (fill, ink) = target_colors(target);
        let ink = if selected { ink } else { p.accent };
        self.action_track().child(
            row()
                .size_full()
                .rounded(px(8.))
                .gap(px(6.))
                .justify_center()
                .when(selected, |el| {
                    el.bg(fill)
                        .shadow(vec![selection_shadow()])
                        .group_hover("device-row", |s| s.opacity(0.86))
                })
                .when(!selected, |el| el.group_hover("device-row", move |s| s.bg(p.tile)))
                .child(self.route_mark(icon, selected, ink, 16.))
                .child(strong(label).text_size(px(13.)).text_color(ink)),
        )
    }

    /// Each end is a real keyboard control. The sliding backing is only an
    /// indicator, so pointer targets never move during the animation.
    pub(super) fn selector(
        &self,
        index: usize,
        link: Link,
        name: &str,
        selected: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette;
        let target = self.target_of(link);
        let width = self.segment_width();
        let (fill, selected_ink) = target_colors(target);
        let left = Direction::ToWindows;
        let right = Direction::ToLinux;
        let spring = SpringAnimation::new(SpringConfig::new(440., 37., 1.))
            .to(f32::from(target == right))
            .playback(if self.reduced { SpringPlayback::Completed } else { SpringPlayback::Running });
        let highlight = div()
            .absolute()
            .top(px(3.))
            .w(px(width))
            .h(px(30.))
            .rounded(px(8.))
            .when(selected, |el| el.bg(fill).shadow(vec![selection_shadow()]))
            .with_spring(("target", index), spring, move |el, t| el.left(px(3. + width * t)));
        let key = |side: Direction, icon: Icon| {
            let active = selected && side == target;
            let ink = if active { selected_ink } else { p.muted };
            let label = if active {
                format!("Remove {name} from the queue")
            } else {
                format!("Update {name} on {} using {}", side.target(), side.source())
            };
            self.button(
                (if side == left { "set-windows" } else { "set-linux" }, index),
                label.clone(),
                if active { Action::Toggle(link) } else { Action::Route(link, side) },
                cx,
            )
            .tooltip(move |_, cx| cx.new(|_| Tip(label.clone().into())).into())
            .role(Role::CheckBox)
            .aria_toggled(if active { Toggled::True } else { Toggled::False })
            .w(px(width))
            .h(px(30.))
            .rounded(px(8.))
            .gap(px(6.))
            .justify_center()
            .flex_none()
            .text_color(ink)
            .text_size(px(13.))
            .when(!active, |el| el.hover(move |s| s.bg(p.tile.opacity(0.82))))
            .when(active, |el| el.hover(|s| s.bg(gpui::black().opacity(0.08))))
            .focus_visible(move |s| s.border_color(if active { ink } else { p.accent }))
            .child(self.route_mark(icon, active, ink, 15.))
            .child(strong(side.target()))
        };
        self.action_track()
            .child(highlight)
            .child(key(left, Icon::Windows))
            .child(key(right, Icon::Linux))
    }
}

fn selection_shadow() -> BoxShadow {
    BoxShadow::new(px(0.), px(1.), gpui::black().opacity(0.18)).blur_radius(px(2.))
}

pub(super) fn target_colors(target: Direction) -> (Hsla, Hsla) {
    match target {
        Direction::ToLinux => (rgb(GOLD).into(), rgb(NAVY).into()),
        Direction::ToWindows => (rgb(BLUE).into(), gpui::white()),
    }
}

/// Counts refer to changes *on* each operating system. An exported app is
/// a file on the user's desktop, never a change to the Windows installation.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) struct Targets {
    pub windows: usize,
    pub linux: usize,
}

impl Targets {
    fn count(changes: impl Iterator<Item = Direction>) -> Self {
        let mut targets = Self::default();
        for target in changes {
            match target {
                Direction::ToWindows => targets.windows += 1,
                Direction::ToLinux => targets.linux += 1,
            }
        }
        targets
    }

    pub fn total(self) -> usize {
        self.windows + self.linux
    }
    pub fn mixed(self) -> bool {
        self.windows > 0 && self.linux > 0
    }
}

impl Dashboard {
    pub(super) fn saved_targets(&self) -> Targets {
        Targets::count(
            self.queue
                .links
                .iter()
                .map(|&link| self.target_of(link))
                .chain(self.queue.settings.iter().map(|s| s.target))
                .chain(self.queue.creations.iter().map(|c| c.target))
                .chain(self.queue.actions.iter().map(|s| s.target)),
        )
    }

    pub(super) fn restore_targets(&self) -> Targets {
        let Some(backup) = &self.report.undo else { return Targets::default() };
        Targets::count(
            backup
                .devices
                .iter()
                .map(|(_, target)| *target)
                .chain(backup.settings.iter().map(|(_, s)| s.target))
                .chain(backup.creations.iter().map(|(_, target)| *target))
                .chain(backup.actions.iter().map(|(_, a)| a.target)),
        )
    }

    pub(super) fn destinations(&self) -> Targets {
        match self.page {
            Page::Undo => self.restore_targets(),
            Page::Complete => {
                Targets { linux: self.finished.linux + self.outcome.paired, ..self.finished }
            }
            _ => {
                let mut targets = self.saved_targets();
                targets.linux += self.extras.pairings.len();
                targets
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Direction::*, Id};

    #[test]
    fn dragging_cannot_move_addresses_remove_pairings_or_target_a_read_only_drive() {
        let id = Id {
            adapter: "12:34:56:78:90:CD".parse().unwrap(),
            address: "C2:B0:34:17:00:02".parse().unwrap(),
        };
        let exact = Transfer::Pair(Link { windows: id, linux: id });
        assert!(exact.allowed(ToWindows, false));
        assert!(!exact.allowed(ToWindows, true));
        assert!(exact.allowed(ToLinux, true));

        let other = Id { address: "C2:B0:34:17:00:05".parse().unwrap(), ..id };
        let suggested = Transfer::Pair(Link { windows: id, linux: other });
        for target in [ToWindows, ToLinux] {
            assert!(!suggested.allowed(target, false));
            let add = Transfer::Add(DeviceAction { id, target, operation: Operation::Add });
            assert!(add.allowed(target, false));
            assert!(!add.allowed(target.reverse(), false));
            assert_eq!(add.allowed(target, true), target == ToLinux);
            let remove = Transfer::Add(DeviceAction { id, target, operation: Operation::Remove });
            assert!(!remove.allowed(target, false));
        }
    }

    #[test]
    fn key_counts_show_only_changes_to_each_destination() {
        let counts = Targets::count([ToLinux, ToLinux, ToWindows].into_iter());
        assert!(counts.mixed());
        assert_eq!((counts.linux, counts.windows, counts.total()), (2, 1, 3));
        assert!(!Targets::count([ToLinux].into_iter()).mixed());
        assert!(!Targets::default().mixed());
    }
}
