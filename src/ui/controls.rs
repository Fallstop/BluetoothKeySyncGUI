use gpui::{
    BoxShadow, Context, Div, ElementId, FontWeight, Hsla, Role, SharedString, Stateful, div,
    prelude::*, px, rgb, transparent_black,
};
use std::time::Duration;

use super::{
    Action, Dashboard, Icon,
    theme::{DISPLAY, NAVY, gradient},
};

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
    div()
        .font_family(DISPLAY)
        .text_size(px(28.))
        .line_height(px(35.))
        .font_weight(FontWeight::BOLD)
        .child(text.into())
}

pub(super) fn legend(text: impl Into<SharedString>, ink: Hsla) -> Div {
    div()
        .font_family("monospace")
        .font_weight(FontWeight::BOLD)
        .text_size(px(11.))
        .line_height(px(16.))
        .text_color(ink)
        .child(text.into())
}

pub(super) struct Tip(pub SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        self.bubble()
    }
}

impl Tip {
    pub(super) fn bubble(&self) -> Div {
        div()
            .max_w(px(300.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(7.))
            .bg(rgb(NAVY))
            .text_color(gpui::white())
            .border_1()
            .border_color(rgb(0x4c5177))
            .font_family("DM Sans")
            .text_size(px(13.))
            .child(self.0.clone())
    }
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
        let p = self.palette;
        row()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .rounded(px(9.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(p.accent))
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
        self.button(id, name, action, cx).hover(move |s| s.bg(p.hover)).active(move |s| s.bg(p.line))
    }

    pub(super) fn tool(
        &self,
        label: &'static str,
        icon: Icon,
        action: Action,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let blue =
            self.layout.folded && matches!(action, Action::Undo | Action::Refresh | Action::Help);
        let ink = if blue { gpui::white() } else { self.palette.muted };
        let tooltip = match action {
            Action::Help if !self.help => "Help and appearance  ·  F1",
            Action::Refresh => "Refresh  ·  Ctrl+R",
            Action::FindDevice => "Find a device  ·  Ctrl+F",
            Action::CloseFind => "Close search  ·  Esc",
            _ => label,
        };
        self.button(label, label, action, cx)
            .size(px(if self.layout.folded { 30. } else { 34. }))
            .flex_none()
            .justify_center()
            .hover(move |s| s.bg(ink.opacity(0.13)))
            .active(move |s| s.bg(ink.opacity(0.24)))
            .focus_visible(move |s| s.border_color(ink))
            .tooltip(move |_, cx| cx.new(|_| Tip(tooltip.into())).into())
            .child(icon.draw(18., ink))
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
            Action::Edit(super::advanced::Edit::Reveal) => "reveal-keys",
            _ => label,
        };
        self.hit(id, label, action, cx)
            .h(px(36.))
            .px(px(9.))
            .gap(px(7.))
            .flex_none()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.accent)
            .when_some(icon, |el, icon| el.child(icon.draw(16., p.accent)))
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
        let ink = if action.is_some() { gpui::white() } else { p.muted };
        let button = match action {
            Some(action) => self
                .button("primary", label.clone(), action, cx)
                .bg(gradient(0x5863fa, 0x3e44d9))
                .border_color(rgb(0x393ec6))
                .shadow(vec![
                    BoxShadow::new(px(0.), px(1.), rgb(0x929aff).into()).inset(),
                    BoxShadow::new(px(0.), px(3.), rgb(0x252b98).into()),
                    BoxShadow::new(px(0.), px(5.), gpui::black().opacity(0.17)).blur_radius(px(8.)),
                ])
                .hover(|s| s.bg(gradient(0x6977ff, 0x5156ee)))
                .relative()
                .active(|s| {
                    s.top(px(2.)).shadow(vec![BoxShadow::new(px(0.), px(1.), rgb(0x262c97).into())])
                })
                .focus_visible(move |s| {
                    s.border_color(gpui::white())
                        .shadow(vec![BoxShadow::new(px(0.), px(0.), p.accent).spread_radius(px(2.))])
                }),
            None => row().id("primary").bg(p.hover).border_1().border_color(p.line),
        };
        button
            .rounded(px(12.))
            .px(px(if self.compact { 14. } else { 19. }))
            .h(px(if self.compact { 41. } else { 46. }))
            .flex_none()
            .gap(px(14.))
            .justify_center()
            .text_size(px(15.))
            .text_color(ink)
            .child(strong(label))
            .child(icon.draw(18., ink))
    }

    pub(super) fn bottom(&self) -> Div {
        row()
            .flex_none()
            .h(px(if self.compact { 66. } else { 82. }))
            .gap(px(6.))
            .border_t_1()
            .border_color(self.palette.line)
            .justify_between()
    }

    pub(super) fn notification(&self, notice: &super::Notice, cx: &Context<Self>) -> Div {
        let (message, icon, color) = match notice {
            super::Notice::Discard(_) => {
                let p = self.palette;
                return row()
                    .flex_none()
                    .rounded(px(11.))
                    .bg(p.warn.opacity(0.08))
                    .px(px(10.))
                    .py(px(4.))
                    .gap(px(7.))
                    .child(Icon::Warning.draw(17., p.warn))
                    .child(strong("Discard this draft?").text_size(px(14.)))
                    .child(spacer())
                    .child(self.text_button("Keep editing", None, Action::Dismiss, cx))
                    .child(
                        self.text_button("Discard", None, Action::DiscardDraft, cx)
                            .text_color(p.danger),
                    );
            }
            super::Notice::Warning(message) => (message, Icon::Warning, self.palette.warn),
            super::Notice::Saved(message) => (message, Icon::CircleCheck, self.palette.ok),
        };
        row()
            .px(px(12.))
            .py(px(6.))
            .gap(px(10.))
            .flex_none()
            .rounded(px(11.))
            .bg(color.opacity(0.09))
            .border_1()
            .border_color(color.opacity(0.25))
            .child(icon.draw(18., color))
            .child(
                div()
                    .id("notice-text")
                    .flex_1()
                    .min_w(px(0.))
                    .max_h(px(if self.compact { 63. } else { 105. }))
                    .overflow_y_scroll()
                    .text_size(px(14.))
                    .child(message.to_owned()),
            )
            .child(self.tool("Dismiss", Icon::Close, Action::Dismiss, cx))
    }
}
