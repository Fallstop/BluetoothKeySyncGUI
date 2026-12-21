//! A zeroizing text field shared by the BitLocker and pairing prompts.
//! Rendering, accessibility and text input get only the length and selection.
use std::{cell::Cell, ops::Range, rc::Rc};

use super::field::Field;
use gpui::{
    Bounds, ClipboardItem, Context, Div, ElementInputHandler, EntityInputHandler, FocusHandle,
    KeyDownEvent, MouseButton, Pixels, Point, Role, UTF16Selection, Window, canvas, fill, point,
    prelude::*, px, size,
};
use zeroize::Zeroizing;

use super::{Action, Dashboard, controls::row};

pub(super) struct Masked {
    pub focus: FocusHandle,
    pub field: Field,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Masked {
    pub fn new(cx: &Context<Dashboard>) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true).tab_index(0),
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
    fn masked(&self) -> Option<&Masked> {
        self.pin.as_ref().map(|p| &p.input).or_else(|| self.unlock.as_ref().map(|u| &u.input))
    }

    fn masked_mut(&mut self) -> Option<&mut Masked> {
        if let Some(pin) = &mut self.pin {
            return Some(&mut pin.input);
        }
        self.unlock.as_mut().map(|u| &mut u.input)
    }

    pub(super) fn secret_input(
        &self,
        label: &'static str,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let form = self.masked().expect("active credential form");
        let focus = form.focus.clone();
        let focused = focus.is_focused(window);
        let field = &form.field;
        let n = field.len();
        let selected = field.selection();
        let cursor = field.cursor;
        let position = form.bounds.clone();
        let entity = cx.entity();
        let p = self.palette;
        row()
            .id("secret-input")
            .track_focus(&focus)
            .tab_index(0)
            .role(Role::PasswordInput)
            .aria_label(label)
            .cursor_text()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    let Some(form) = this.masked_mut() else { return };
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
            )
    }

    pub(super) fn paste_secret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.masked() else { return };
        window.focus(&form.focus, cx);
        if let Some(item) = cx.read_from_clipboard() {
            self.paste(item, window, cx);
        }
    }

    pub(super) fn secret_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let submit = if self.pin.is_some() { Action::SubmitPin } else { Action::SubmitUnlock };
        let Some(form) = self.masked_mut() else { return false };
        if !form.focus.is_focused(window) {
            return false;
        }
        let stroke = &event.keystroke;
        match stroke.key.as_str() {
            "enter" if form.field.marked.is_none() => self.act(submit, window, cx),
            "v" if stroke.modifiers.control => self.paste_secret(window, cx),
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
        Some(self.masked()?.field.len())
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = self.masked_mut() {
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
        let n = self.masked()?.field.len();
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
        let field = &self.masked()?.field;
        Some(UTF16Selection { range: field.selection(), reversed: field.cursor < field.anchor })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.masked()?.field.marked.clone()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = self.masked_mut() {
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
        self.edit_secret(range, text, false, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_secret(range, text, true, window, cx);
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
    fn edit_secret(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        mark: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.help {
            return;
        }
        let Some(form) = self.masked_mut() else { return };
        if !form.focus.is_focused(window) {
            return;
        }
        let accepted = form.field.replace(range, text, mark);
        window.notify_text_input_changed(&form.focus);
        self.info = (!accepted).then(|| super::Notice::Warning("Enter one line.".to_owned()));
        cx.notify();
    }
}
