//! Visible, single-line GPUI input for non-sensitive device preferences.
//! Selection is measured in characters, GPUI shapes UTF-8 and IMEs use UTF-16.
use std::{cell::RefCell, ops::Range, rc::Rc};

use gpui::{
    Bounds, ClipboardItem, ContentMask, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, Render, Role, ShapedLine, TextAlign,
    TextRun, UTF16Selection, Window, canvas, fill, point, prelude::*, px, size,
};

use super::{controls::row, field::Field, theme::Theme};

pub(super) struct Changed;

pub(super) struct Input {
    buffer: Field,
    focus: FocusHandle,
    label: &'static str,
    hint: &'static str,
    layout: Rc<RefCell<Option<(Pixels, ShapedLine)>>>,
    selecting: bool,
}

impl EventEmitter<Changed> for Input {}

impl Input {
    pub(super) fn new(label: &'static str, value: &str, cx: &mut Context<Self>) -> Self {
        let mut buffer = Field::default();
        buffer.replace(None, value, false);
        Self {
            buffer,
            focus: cx.focus_handle().tab_stop(true),
            label,
            hint: "Default",
            layout: Rc::default(),
            selecting: false,
        }
    }

    pub(super) fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }

    pub(super) fn search(cx: &mut Context<Self>) -> Self {
        Self { hint: "Find by name, type or address", ..Self::new("Find a device", "", cx) }
    }

    pub(super) fn focus_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.position(0, false);
        self.buffer.position(self.buffer.len(), true);
        window.focus(&self.focus, cx);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    pub(super) fn focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    pub(super) fn value(&self) -> &str {
        self.buffer.text()
    }

    pub(super) fn set(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer.replace(Some(0..self.buffer.len()), text, false);
        cx.notify();
    }

    fn byte(&self, at: usize) -> usize {
        self.value().char_indices().nth(at).map_or(self.value().len(), |(n, _)| n)
    }
    fn utf16(&self, at: usize) -> usize {
        self.value()[..self.byte(at)].encode_utf16().count()
    }
    fn character(&self, offset: usize) -> usize {
        let mut units = 0;
        self.value()
            .chars()
            .take_while(|c| {
                units += c.len_utf16();
                units <= offset
            })
            .count()
    }
    fn span(&self, r: Range<usize>) -> Range<usize> {
        self.character(r.start)..self.character(r.end)
    }
    fn units(&self, r: Range<usize>) -> Range<usize> {
        self.utf16(r.start)..self.utf16(r.end)
    }

    fn index(&self, x: Pixels) -> usize {
        let layout = self.layout.borrow();
        let Some((left, line)) = layout.as_ref() else { return 0 };
        let at = line.closest_index_for_x(x - *left);
        line.text.get(..at).map_or(0, |v| v.chars().count())
    }
    fn changed(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.emit(Changed);
        cx.notify();
    }
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        match key {
            "v" if modifiers.control => {
                if let Some(item) = cx.read_from_clipboard() {
                    self.paste(item, window, cx);
                }
            }
            "c" | "x" if modifiers.control => {
                let r = self.buffer.selection();
                if !r.is_empty() {
                    let text = self.value()[self.byte(r.start)..self.byte(r.end)].to_owned();
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    if key == "x" {
                        self.buffer.replace(None, "", false);
                        self.changed(window, cx);
                    }
                }
            }
            "enter" if self.buffer.marked.is_none() => window.focus_next(cx),
            _ if self.buffer.edit_key(key, modifiers.control, modifiers.shift) => {
                self.changed(window, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl EntityInputHandler for Input {
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.value().encode_utf16().count())
    }
    fn set_selected_text_range(
        &mut self,
        r: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = self.span(r);
        self.buffer.position(span.start, false);
        self.buffer.position(span.end, true);
        self.changed(window, cx);
    }
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let span = self.span(r);
        *adjusted = Some(self.units(span.clone()));
        self.value().get(self.byte(span.start)..self.byte(span.end)).map(str::to_owned)
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.units(self.buffer.selection()),
            reversed: self.buffer.cursor < self.buffer.anchor,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buffer.marked.clone().map(|r| self.units(r))
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.buffer.marked = None;
        self.changed(window, cx);
    }
    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.replace_text_in_range(None, text.trim_end_matches(['\n', '\r']), window, cx);
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = r.map(|r| self.span(r));
        if self.buffer.replace(span, text, false) {
            self.changed(window, cx);
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let span = r.map(|r| self.span(r));
        if self.buffer.replace(span, text, true) {
            self.changed(window, cx);
        }
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.borrow();
        let (left, line) = layout.as_ref()?;
        let span = self.span(r);
        let x = |i| *left + line.x_for_index(self.byte(i));
        Some(Bounds::new(
            point(x(span.start), bounds.top()),
            size((x(span.end) - x(span.start)).max(px(1.)), bounds.size.height),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.utf16(self.index(p.x)))
    }
}

impl Render for Input {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Theme::palette(window, cx);
        let focus = self.focus.clone();
        let focused = focus.is_focused(window);
        let selection = self.buffer.selection();
        let range = self.byte(selection.start)..self.byte(selection.end);
        let cursor = self.byte(self.buffer.cursor);
        let layout = self.layout.clone();
        let entity = cx.entity();
        let empty = self.value().is_empty();
        let text = if empty { self.hint } else { self.value() }.to_string();
        row()
            .id("preference-input")
            .track_focus(&focus)
            .tab_index(0)
            .role(Role::TextInput)
            .aria_label(self.label)
            .cursor_text()
            .w_full()
            .h(px(36.))
            .rounded(px(8.))
            .px(px(10.))
            .border_1()
            .border_color(if focused { p.accent } else { p.line })
            .bg(p.tile)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    if e.click_count >= 2 {
                        this.buffer.edit_key("a", true, false);
                    } else {
                        this.buffer.position(this.index(e.position.x), e.modifiers.shift);
                    }
                    this.selecting = true;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                if this.selecting && e.pressed_button == Some(MouseButton::Left) {
                    this.buffer.position(this.index(e.position.x), true);
                    cx.notify();
                } else {
                    this.selecting = false;
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                        let run = TextRun {
                            len: text.len(),
                            font: window.text_style().font(),
                            color: if empty { p.muted } else { p.ink },
                            background_color: None,
                            underline: None,
                            strikethrough: None,
                        };
                        let line = window.text_system().shape_line(text.into(), px(14.), &[run], None);
                        let caret = line.x_for_index(cursor);
                        let offset = if focused {
                            (caret - bounds.size.width + px(3.)).max(px(0.))
                        } else {
                            px(0.)
                        };
                        let origin = point(bounds.left() - offset, bounds.center().y - px(10.));
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            if focused {
                                let (left, width, color) = if range.is_empty() {
                                    (caret, px(1.5), p.ink)
                                } else {
                                    let left = line.x_for_index(range.start);
                                    (left, line.x_for_index(range.end) - left, p.muted.opacity(0.32))
                                };
                                window.paint_quad(fill(
                                    Bounds::new(point(origin.x + left, origin.y), size(width, px(20.))),
                                    color,
                                ));
                            }
                            let _ = line.paint(origin, px(20.), TextAlign::Left, None, window, cx);
                        });
                        *layout.borrow_mut() = Some((origin.x, line));
                    },
                )
                .size_full(),
            )
    }
}
