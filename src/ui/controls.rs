use gpui::{
    Context, Div, ElementId, FontWeight, Hsla, Role, SharedString, Stateful, div, prelude::*, px, rgb,
    transparent_black,
};
use std::time::Duration;

use super::{Action, Dashboard, Icon, Page, chrome};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub paper: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub hover: Hsla,
    pub active: Hsla,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            paper: rgb(0x121213).into(),
            ink: rgb(0xfafafa).into(),
            muted: rgb(0xababae).into(),
            line: rgb(0x343436).into(),
            hover: rgb(0x242425).into(),
            active: rgb(0xdadadc).into(),
        }
    }
}

pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}

pub(super) fn column() -> Div {
    div().flex().flex_col()
}

pub(super) fn spacer() -> Div {
    div().flex_1()
}

pub(super) fn strong(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div().text_size(px(25.)).line_height(px(32.)).font_weight(FontWeight::BOLD).child(text.into())
}

impl Dashboard {
    pub(super) fn subtle(&self, text: impl Into<SharedString>) -> Div {
        div().text_size(px(13.)).line_height(px(19.)).text_color(self.palette.muted).child(text.into())
    }

    pub(super) fn data(&self, text: impl Into<SharedString>) -> Div {
        self.subtle(text).font_family("monospace").text_size(px(12.)).truncate()
    }

    pub(super) fn list(&self, id: &'static str) -> Stateful<Div> {
        column().id(id).flex_1().min_h(px(0.)).w_full().overflow_y_scroll().track_scroll(&self.scroll)
    }

    pub(super) fn button(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        row()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .rounded(px(9.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                cx.stop_propagation();
                // The next screen may have a destructive action under the cursor.
                if matches!(action, Action::Apply | Action::Restore)
                    && (event.click_count() > 1
                        || this.page_opened.elapsed() < Duration::from_millis(450))
                {
                    return;
                }
                this.act(action, window, cx);
            }))
    }

    pub(super) fn hit(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        self.button(id, name, action, cx)
            .hover(move |s| s.bg(p.hover))
            .active(move |s| s.bg(p.line))
            .focus_visible(move |s| s.border_color(p.ink))
    }

    pub(super) fn tool(
        &self,
        label: &'static str,
        icon: Icon,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        self.hit(label, label, action, cx)
            .size(px(34.))
            .justify_center()
            .child(icon.draw(19., self.palette.ink))
    }

    pub(super) fn text_button(
        &self,
        label: &'static str,
        icon: Option<Icon>,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        // A label can change while its button still holds keyboard focus.
        let id = match action {
            Action::Back => "page-back",
            Action::PauseMotion => "motion-setting",
            Action::SelectAll => "select-all",
            _ => label,
        };
        self.hit(id, label, action, cx)
            .h(px(36.))
            .px(px(9.))
            .gap(px(7.))
            .flex_none()
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .when_some(icon, |el, icon| el.child(icon.draw(16., p.ink)))
            .child(label)
    }

    pub(super) fn primary(
        &self,
        text: impl Into<SharedString>,
        icon: Icon,
        action: Option<Action>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette;
        let label = text.into();
        let button = match action {
            Some(action) => self
                .button("primary", label.clone(), action, cx)
                .bg(p.ink)
                .hover(move |s| s.bg(p.active))
                .active(move |s| s.bg(p.muted))
                .focus_visible(move |s| s.border_color(p.paper).bg(p.active)),
            None => row().id("primary").bg(p.muted.opacity(0.42)),
        };
        button
            .rounded(px(11.))
            .px(px(20.))
            .h(px(45.))
            .flex_none()
            .gap(px(15.))
            .justify_center()
            .text_size(px(15.))
            .text_color(p.paper)
            .child(strong(label))
            .child(icon.draw(18., p.paper))
    }

    pub(super) fn bottom(&self) -> Div {
        row()
            .flex_none()
            .h(px(if self.compact { 70. } else { 80. }))
            .gap(px(8.))
            .border_t_1()
            .border_color(self.palette.line)
            .justify_between()
    }

    pub(super) fn header(&self, window: &gpui::Window, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.palette;
        let mut bar = row().h(px(if self.compact { 56. } else { 64. })).flex_none().gap(px(4.));
        if self.help || !matches!(self.page, Page::Drives | Page::Devices) {
            bar = bar.child(self.tool("Back", Icon::Back, Action::Back, cx));
        } else {
            bar = bar.child(
                row()
                    .size(px(32.))
                    .rounded(px(9.))
                    .bg(p.ink)
                    .justify_center()
                    .child(Icon::Sync.draw(32., p.paper)),
            );
        }
        bar = bar.child(chrome::title(window));
        if self.pending.is_some() {
            return bar.id("header");
        }
        if !self.help && matches!(self.page, Page::Drives | Page::Devices) {
            if self.report.undo.is_some() {
                bar = bar.child(self.tool("Undo last sync", Icon::Undo, Action::Undo, cx));
            }
            bar = bar.child(self.tool("Refresh", Icon::Refresh, Action::Refresh, cx));
        }
        bar.when(!self.help, |bar| bar.child(self.tool("Help", Icon::Help, Action::Help, cx)))
            .when(matches!(window.window_decorations(), gpui::Decorations::Client { .. }), |bar| {
                bar.child(self.tool("Close window", Icon::Close, Action::CloseWindow, cx).ml(px(6.)))
            })
            .id("header")
    }

    pub(super) fn notification(&self, message: &str, cx: &Context<Self>) -> Div {
        row()
            .px(px(14.))
            .py(px(8.))
            .gap(px(12.))
            .flex_none()
            .rounded(px(10.))
            .bg(self.palette.hover)
            .child(Icon::Warning.draw(18., self.palette.ink))
            .child(div().flex_1().text_size(px(14.)).child(message.to_owned()))
            .child(self.tool("Dismiss", Icon::Close, Action::Dismiss, cx))
    }
}
