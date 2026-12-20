use crate::Direction;
use gpui::{Context, Div, prelude::*, px};

use super::{
    Action, Dashboard, Icon,
    controls::{column, row, strong},
    motion::Bridge,
};

impl Dashboard {
    pub(super) fn bridge(&self, state: Bridge, cx: Option<&Context<Self>>) -> Div {
        let p = self.palette;
        let small = self.compact;
        let height = if small { 68. } else { 104. };
        let side = if small { 94. } else { 116. };
        let dot = if small { 41. } else { 52. };
        let reverse = self.queue.direction == Direction::ToWindows;
        let mixed = if state == Bridge::Done { self.finished_mixed } else { self.mixed() };
        let mut circuit =
            row().relative().flex_1().h(px(height)).justify_center().child(self.motion.drawing(p));
        if state == Bridge::Switch
            && let Some(cx) = cx
        {
            let title = if self.report.read_only.is_some() {
                "Why is Windows read-only?"
            } else if mixed && !self.managing() {
                if reverse { "Set all to Linux" } else { "Set all to Windows" }
            } else {
                "Reverse sync direction"
            };
            circuit = circuit.child(
                self.button("direction", title, Action::Switch, cx)
                    .rounded_full()
                    .size(px(dot + 7.))
                    .focus_visible(move |s| s.border_color(p.ink))
                    .on_hover(cx.listener(|this, &hovered, _, cx| {
                        this.hover_direction = hovered;
                        cx.notify();
                    })),
            );
        }
        let endpoint = |icon: Icon, size| {
            row().w(px(side)).flex_none().justify_center().child(icon.draw(size, p.ink))
        };
        let label = |name, is_left| {
            column().items_center().w(px(side)).flex_none().child(strong(name).text_size(px(16.))).when(
                state == Bridge::Switch,
                |el| {
                    el.child(self.subtle(if self.managing() {
                        let target = if is_left { Direction::ToWindows } else { Direction::ToLinux };
                        let n = if is_left {
                            usize::from(self.extras.export.is_some())
                        } else {
                            self.extras.pairings.len()
                        } + self.queue.settings.iter().filter(|e| e.target == target).count()
                            + self.queue.actions.iter().filter(|a| a.target == target).count()
                            + self
                                .queue
                                .links
                                .iter()
                                .filter(|&&link| self.target_of(link) == target)
                                .count();
                        super::pages::count(n, "change")
                    } else if mixed {
                        let count = self
                            .queue
                            .links
                            .iter()
                            .filter(|link| (self.target_of(**link) == Direction::ToLinux) == is_left)
                            .count();
                        format!("Keep {count}")
                    } else if is_left != reverse {
                        "Keep".to_owned()
                    } else {
                        "Update".to_owned()
                    }))
                },
            )
        };
        column()
            .w_full()
            .flex_none()
            .pt(px(if small { 2. } else { 8. }))
            .pb(px(if small { 10. } else { 16. }))
            .child(
                row()
                    .w_full()
                    .child(endpoint(Icon::Windows, if small { 36. } else { 47. }))
                    .child(circuit)
                    .child(endpoint(Icon::Linux, if small { 45. } else { 58. })),
            )
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(label("Windows", true))
                    .when(state == Bridge::Switch, |el| {
                        if let Some(cx) = cx {
                            let locked = self.report.read_only.is_some();
                            let (icon, title) = if locked {
                                (Icon::Lock, "Windows read-only")
                            } else if self.managing() {
                                (Icon::Swap, "Switch sync direction")
                            } else if mixed {
                                (Icon::Swap, if reverse { "All to Linux" } else { "All to Windows" })
                            } else {
                                (Icon::Swap, "Switch direction")
                            };
                            el.child(
                                self.hit("reverse", title, Action::Switch, cx)
                                    .gap(px(6.))
                                    .px(px(9.))
                                    .h(px(29.))
                                    .child(icon.draw(15., p.muted))
                                    .child(self.subtle(title)),
                            )
                        } else {
                            el
                        }
                    })
                    .child(label("Linux", false)),
            )
    }
}
