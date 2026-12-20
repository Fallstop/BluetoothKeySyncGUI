//! BitLocker credentials exist only while the user is unlocking a drive.
//! The window, accessibility tree, and input service only get masked text.
use std::{cell::Cell, ops::Range, rc::Rc};

use crate::PendingUnlock;

use super::field::Field;
use gpui::{
    Bounds, ClipboardItem, Context, Div, ElementInputHandler, EntityInputHandler, FocusHandle,
    KeyDownEvent, MouseButton, Pixels, Point, Role, UTF16Selection, Window, canvas, fill, point,
    prelude::*, px, size,
};
use zeroize::Zeroizing;

use super::{
    Action, Busy, Dashboard, Icon, Page,
    controls::{column, heading, row, spacer, strong},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Recovery {
    Personal,
    Organization,
    Help,
}

impl Recovery {
    // Only fixed Microsoft destinations. No device or credential data is sent.
    pub(super) fn url(self) -> &'static str {
        match self {
            Self::Personal => "https://aka.ms/myrecoverykey",
            Self::Organization => "https://aka.ms/aadrecoverykey",
            Self::Help => {
                "https://support.microsoft.com/en-us/windows/security/encryption/find-your-bitlocker-recovery-key"
            }
        }
    }
}

pub(super) struct Unlock {
    challenge: PendingUnlock,
    focus: FocusHandle,
    expiry: Option<gpui::Task<()>>,
    field: Field,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Unlock {
    pub(super) fn focus_input(&self, window: &mut Window, cx: &mut Context<Dashboard>) {
        window.focus(&self.focus, cx);
    }

    pub(super) fn new(challenge: PendingUnlock, cx: &Context<Dashboard>) -> Self {
        Self {
            challenge,
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
            expiry: None,
            field: Field::default(),
            bounds: Rc::default(),
        }
    }
}

const STEP: f32 = 9.;
fn first_visible(bounds: Bounds<Pixels>, cursor: usize) -> usize {
    cursor.saturating_sub(((f32::from(bounds.size.width) - 3.) / STEP) as usize)
}

impl Dashboard {
    pub(super) fn unlock_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(form) = self.unlock.as_mut() else { return column() };
        if form.expiry.is_none() {
            window.focus(&form.focus, cx);
            form.expiry = Some(cx.spawn_in(window, async |this, cx| {
                cx.background_executor().timer(PendingUnlock::IDLE_TIMEOUT).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.navigate(Page::Drives);
                    this.notice("Linux access expired. Choose Unlock & compare to try again.");
                    window.focus(&this.focus, cx);
                    cx.notify();
                });
            }));
        }
        let focus = form.focus.clone();
        let focused = focus.is_focused(window);
        let retry = form.challenge.retry;
        let field = &form.field;
        let format = field.needs_grouping().then_some(field.verbatim);
        let n = field.len();
        let ready = n > 0 && field.marked.is_none();
        let selected = field.selection();
        let cursor = field.cursor;
        let position = form.bounds.clone();
        let entity = cx.entity();
        let p = self.palette;
        let input = row()
            .id("bitlocker")
            .track_focus(&focus)
            .tab_index(0)
            .role(Role::PasswordInput)
            .aria_label("BitLocker password or recovery key")
            .cursor_text()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    let Some(form) = &mut this.unlock else { return };
                    window.focus(&form.focus, cx);
                    let bounds = form.bounds.get();
                    let col = (f32::from(ev.position.x - bounds.left()) / STEP).round() as usize;
                    let index = first_visible(bounds, form.field.cursor) + col;
                    form.field.position(index, ev.modifiers.shift);
                    cx.notify();
                }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        position.set(bounds);
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                        let left = first_visible(bounds, cursor);
                        let middle = bounds.center().y;
                        let x = |i: usize| bounds.left() + px(STEP * (i - left) as f32);
                        for i in left..n {
                            if x(i + 1) > bounds.right() {
                                break;
                            }
                            if focused && selected.contains(&i) {
                                window.paint_quad(fill(
                                    Bounds::new(point(x(i), middle - px(12.)), size(px(STEP), px(24.))),
                                    p.muted.opacity(0.3),
                                ));
                            }
                            window.paint_quad(
                                fill(
                                    Bounds::new(
                                        point(x(i) + px(2.), middle - px(2.5)),
                                        size(px(5.), px(5.)),
                                    ),
                                    p.ink,
                                )
                                .corner_radii(px(3.)),
                            );
                        }
                        if focused && selected.is_empty() {
                            window.paint_quad(fill(
                                Bounds::new(point(x(cursor), middle - px(10.)), size(px(1.5), px(20.))),
                                p.ink,
                            ));
                        }
                    },
                )
                .size_full(),
            );
        let name = self
            .chosen
            .and_then(|i| self.drives.get(i))
            .map(|d| format!("{}  ·  {}", d.title(), d.location()))
            .unwrap_or_default();
        let link = |label, destination| {
            self.text_button(label, None, Action::RecoveryHelp(destination), cx)
                .child(Icon::External.draw(14., p.muted))
        };
        let body = self
            .list("unlock")
            .pt(px(if self.compact { 8. } else { 42. }))
            .when(!self.compact, |el| el.child(Icon::Lock.draw(34., p.ink)))
            .child(heading("Unlock BitLocker").mt(px(if self.compact { 6. } else { 18. })))
            .child(self.subtle(name).mt(px(6.)).truncate())
            .child(strong("Password or 48-digit recovery key").mt(px(28.)).text_size(px(14.)))
            .child(
                row()
                    .h(px(52.))
                    .flex_none()
                    .gap(px(8.))
                    .mt(px(9.))
                    .pl(px(15.))
                    .pr(px(7.))
                    .border_1()
                    .border_color(if focused { p.ink } else { p.line })
                    .rounded(px(10.))
                    .child(input)
                    .child(self.text_button("Paste", None, Action::PasteUnlock, cx)),
            )
            .when_some(format, |el, verbatim| {
                el.child(
                    row()
                        .mt(px(4.))
                        .flex_none()
                        .gap(px(6.))
                        .child(self.subtle(if verbatim {
                            "Using password as typed"
                        } else {
                            "48-digit recovery key"
                        }))
                        .child(self.text_button(
                            if verbatim { "Use as recovery key" } else { "Use as password" },
                            Some(Icon::Swap),
                            Action::ToggleUnlockFormat,
                            cx,
                        )),
                )
            })
            .when(format.is_none(), |el| {
                el.child(
                    self.subtle(if retry {
                        "Couldn’t unlock the drive. Check the password or try the recovery key."
                    } else {
                        "Used only for this session. The app doesn’t save your key."
                    })
                    .when(retry, |el| el.text_color(p.ink))
                    .mt(px(10.)),
                )
            })
            .child(strong("Find your recovery key").text_size(px(14.)).mt(px(if self.compact {
                18.
            } else {
                36.
            })))
            .child(
                row()
                    .flex_none()
                    .flex_wrap()
                    .mt(px(4.))
                    .ml(px(-9.))
                    .child(link("Microsoft account", Recovery::Personal))
                    .child(link("Work or school", Recovery::Organization))
                    .child(link("More help", Recovery::Help)),
            );
        column().flex_1().min_h(px(0.)).child(body).child(
            self.bottom()
                .child(self.text_button("Cancel", Some(Icon::Back), Action::Back, cx))
                .child(spacer())
                .child(self.primary(
                    "Unlock & compare",
                    Icon::Right,
                    ready.then_some(Action::SubmitUnlock),
                    cx,
                )),
        )
    }

    pub(super) fn submit_unlock(&mut self, cx: &mut Context<Self>) {
        if self.unlock.as_ref().is_none_or(|form| form.field.len() == 0 || form.field.marked.is_some())
        {
            return;
        }
        let Some(form) = self.unlock.take() else { return };
        self.begin(Busy::Unlocking);
        let secret = form.field.into_secret();
        let load = cx.background_spawn(async move { form.challenge.unlock(secret) });
        self.finish_open(load, cx);
    }

    pub(super) fn paste_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.unlock else { return };
        window.focus(&form.focus, cx);
        if let Some(item) = cx.read_from_clipboard() {
            self.paste(item, window, cx);
        }
    }

    pub(super) fn toggle_unlock_format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.unlock {
            form.field.verbatim = !form.field.verbatim;
            form.focus_input(window, cx);
        }
    }

    pub(super) fn unlock_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(form) = &mut self.unlock else { return false };
        if !form.focus.is_focused(window) {
            return false;
        }
        let stroke = &event.keystroke;
        match stroke.key.as_str() {
            "enter" if form.field.marked.is_none() => self.act(Action::SubmitUnlock, window, cx),
            "v" if stroke.modifiers.control => self.paste_unlock(window, cx),
            key if form.field.edit_key(key, stroke.modifiers.control, stroke.modifiers.shift) => {
                window.notify_text_input_changed(&form.focus);
                cx.notify();
            }
            _ => return false,
        }
        true
    }
}

impl EntityInputHandler for Dashboard {
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        // Each displayed bullet occupies one UTF-16 unit.
        Some(self.unlock.as_ref()?.field.len())
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = &mut self.unlock {
            form.field.position(range.start, false);
            form.field.position(range.end, true);
            window.notify_text_input_changed(&form.focus);
            cx.notify();
        }
    }

    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let n = self.unlock.as_ref()?.field.len();
        let span = range.start.min(n)..range.end.min(n);
        *adjusted = Some(span.clone());
        Some("•".repeat(span.len()))
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let field = &self.unlock.as_ref()?.field;
        Some(UTF16Selection { range: field.selection(), reversed: field.cursor < field.anchor })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.unlock.as_ref()?.field.marked.clone()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.unlock {
            form.field.marked = None;
            window.notify_text_input_changed(&form.focus);
            cx.notify();
        }
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text().map(Zeroizing::new) {
            self.replace_text_in_range(None, text.trim_end_matches(['\r', '\n']), window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_unlock(range, text, false, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_unlock(range, text, true, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl Dashboard {
    fn edit_unlock(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        mark: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.unlock else { return };
        if !form.focus.is_focused(window) || self.help {
            return;
        }
        let accepted = form.field.replace(range, text, mark);
        window.notify_text_input_changed(&form.focus);
        self.info = (!accepted).then(|| "Enter a single password or recovery key.".to_owned());
        cx.notify();
    }
}
