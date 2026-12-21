//! Two leaves of one native window. Painting, the compositor input region and
//! resize grips all use the same dimensions, even when the hinge turns 90°.
use gpui::{
    App, Bounds, BoxShadow, Context, CursorStyle, Decorations, Div, MouseButton, Pixels, ResizeEdge,
    Window, WindowButton, WindowButtonLayout, div, point, prelude::*, px, rgb, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::{
        shape::{self, ConnectionExt},
        xproto,
    },
    rust_connection::RustConnection,
};

use super::{
    Action, Dashboard, Icon, Page,
    controls::{Tip, column, row, strong},
    theme::{DISPLAY, gradient},
};

const GAP: f32 = 12.;
const EDGE: f32 = 6.;
const UNFOLDED_MIN: f32 = 836.;
pub(super) const INITIAL_WIDTH: f32 = 1000.;

#[derive(Clone, Copy)]
pub(super) struct FoldOrigin {
    display: gpui::DisplayId,
    work_width: Pixels,
    scale: f32,
    width: Pixels,
}

impl FoldOrigin {
    pub fn capture(window: &Window, cx: &App) -> Option<Self> {
        let display = window.display(cx)?;
        Some(Self {
            display: display.id(),
            work_width: display.visible_bounds().size.width,
            scale: window.scale_factor(),
            width: window.viewport_size().width,
        })
    }

    fn restore(self, previous: Option<Self>) -> Option<Pixels> {
        // Wayland can report output bounds at an integer scale while the
        // surface uses a fractional scale. Trust the size that already fit
        // unless the user has changed displays, resolution or scaling.
        if let Some(old) = previous
            && old.display == self.display
            && old.work_width == self.work_width
            && old.scale == self.scale
        {
            return Some(old.width);
        }
        let available = self.work_width - px(24.);
        let desired = previous.map_or(px(INITIAL_WIDTH), |old| old.width);
        (available >= px(UNFOLDED_MIN)).then_some(desired.min(available))
    }
}

fn wayland(window: &Window) -> bool {
    matches!(
        HasWindowHandle::window_handle(window).map(|h| h.as_raw()),
        Ok(RawWindowHandle::Wayland(_))
    )
}

#[derive(Clone, Copy, Default, PartialEq)]
struct Leaf {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
}

impl Leaf {
    fn panel(self) -> Div {
        column()
            .absolute()
            .left(px(self.x))
            .top(px(self.y))
            .w(px(self.w))
            .h(px(self.h))
            .rounded(px(self.r))
    }

    // Short bands at rounded corners. Leave a three-pixel grip beyond the
    // painted edge without stealing clicks in the open areas of the hinge.
    fn region(self, output: &mut Vec<Bounds<Pixels>>) {
        let r = self.r + 3.;
        let (l, t, w, h) = (self.x - 3., self.y - 3., self.w + 6., self.h + 6.);
        let mut band = |dy, cut, height| {
            output
                .push(Bounds::new(point(px(l + cut), px(t + dy)), size(px(w - 2. * cut), px(height))));
        };
        let mut y = 0.;
        while y < r {
            let step = (r - y).min(3.);
            let cut = (r - (r * r - (r - y - step).powi(2)).sqrt()).floor();
            band(y, cut, step);
            band(h - y - step, cut, step);
            y += step;
        }
        band(r, 0., h - 2. * r);
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Layout {
    deck: Leaf,
    face: Leaf,
    pub folded: bool,
    pub floating: bool,
    pub client: bool,
    scale: f32,
}

impl Layout {
    fn geometry(w: f32, h: f32, scale: f32, client: bool, floating: bool) -> Self {
        let folded = w < UNFOLDED_MIN;
        let margin = if floating || !client { EDGE } else { 0. };
        let (deck, face) = if folded {
            let head = if h < 570. { 54. } else { 66. };
            let y = margin + head + 8.;
            (
                Leaf { x: margin, y: margin, w: w - 2. * margin, h: head, r: 19. },
                Leaf { x: margin, y, w: w - 2. * margin, h: h - y - margin, r: 19. },
            )
        } else {
            let width = (w * 0.294).clamp(238., 348.).round();
            let ledge = if floating || !client { 17. } else { 0. };
            let x = width + margin + GAP;
            let y = margin + ledge;
            (
                Leaf { x: margin, y: margin, w: width, h: h - 2. * margin, r: 32. },
                Leaf { x, y, w: w - x - margin, h: h - 2. * y, r: 26. },
            )
        };
        Self { deck, face, folded, client, floating, scale }
    }

    pub fn measure(window: &Window) -> Self {
        let viewport = window.viewport_size();
        let (client, floating) = match window.window_decorations() {
            Decorations::Server => (false, false),
            Decorations::Client { tiling } => (
                true,
                !window.is_maximized()
                    && !window.is_fullscreen()
                    && !(tiling.left || tiling.right || tiling.top || tiling.bottom),
            ),
        };
        Self::geometry(
            viewport.width.into(),
            viewport.height.into(),
            window.scale_factor(),
            client,
            floating,
        )
    }

    pub fn compact(self) -> bool {
        self.face.w < 614. || self.face.h < 610.
    }

    pub fn pad(self) -> f32 {
        if self.compact() { 19. } else { 28. }
    }

    pub fn stage_height(self) -> f32 {
        self.deck.h
    }

    pub fn deck(self) -> Div {
        self.deck
            .panel()
            .bg(gradient(0x5359f5, 0x3037bf))
            .border_1()
            .border_color(rgb(0x737aff))
            .shadow(vec![
                BoxShadow::new(px(0.), px(2.), rgb(0x9299ff).into()).inset(),
                BoxShadow::new(px(0.), px(-4.), rgb(0x232583).into()).inset(),
                BoxShadow::new(px(0.), px(3.), gpui::black().opacity(0.25)).blur_radius(px(4.)),
            ])
    }

    pub fn face(self, p: super::Palette) -> Div {
        self.face
            .panel()
            .items_center()
            .bg(p.paper)
            .border_1()
            .border_color(if p.dark { p.line } else { gpui::white() })
            .shadow(vec![
                BoxShadow::new(
                    px(0.),
                    px(-3.),
                    if p.dark { rgb(0x111225).into() } else { rgb(0xd5dae9).into() },
                )
                .inset(),
                BoxShadow::new(px(0.), px(3.), gpui::black().opacity(0.24)).blur_radius(px(4.)),
            ])
    }

    fn joints(self) -> [Leaf; 2] {
        [false, true].map(|last| {
            if self.folded {
                let x = self.face.x + if last { self.face.w - 91. } else { 55. };
                Leaf { x, y: self.face.y - 13., w: 36., h: 18., r: 4. }
            } else {
                let y = self.face.y + if last { self.face.h - 127. } else { 75. };
                Leaf { x: self.face.x - GAP - 6., y, w: GAP + 12., h: 52., r: 5. }
            }
        })
    }

    pub fn hinges(
        self,
        enabled: bool,
        cx: &Context<Dashboard>,
    ) -> impl Iterator<Item = gpui::Stateful<Div>> + use<> {
        let label = if self.folded { "Show keycaps  ·  Ctrl+B" } else { "Fold window  ·  Ctrl+B" };
        let app = cx.entity().downgrade();
        self.joints().into_iter().enumerate().map(move |(index, joint)| {
            let segment = |wide: bool| {
                let bar =
                    div().flex_none().bg(gradient(0xe6eaff, 0x858ab4)).rounded(px(2.)).shadow(vec![
                        BoxShadow::new(px(0.), px(2.), rgb(0xffffff).into()).inset(),
                        BoxShadow::new(px(0.), px(-3.), rgb(0x525579).into()).inset(),
                    ]);
                if self.folded {
                    bar.h_full().w(px(if wide { 13. } else { 8. }))
                } else {
                    bar.w_full().h(px(if wide { 20. } else { 12. }))
                }
            };
            joint
                .panel()
                .when(self.folded, |el| el.flex_row())
                .justify_center()
                .items_center()
                .p(px(2.))
                .gap(px(2.))
                .bg(rgb(0x202447))
                .id(("hinge", index))
                .when(enabled, |el| {
                    let app = app.clone();
                    el.role(gpui::Role::Button)
                        .aria_label(label)
                        .tab_index(0)
                        .tab_stop(index == 0)
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0xffcb53)))
                        .focus_visible(|s| s.bg(rgb(0xffcb53)))
                        .active(|s| s.bg(gpui::white()))
                        .tooltip(move |_, cx| cx.new(|_| Tip(label.into())).into())
                        .on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            if event.click_count() <= 1 {
                                let _ = app.update(cx, |this, cx| this.act(Action::Fold, window, cx));
                            }
                        })
                })
                .child(segment(false))
                .child(segment(true))
                .child(segment(false))
        })
    }

    fn region(self) -> Vec<Bounds<Pixels>> {
        let mut region = Vec::with_capacity(64);
        for leaf in [self.face, self.deck].into_iter().chain(self.joints()) {
            leaf.region(&mut region);
        }
        region
    }

    pub fn resize(self, window: &Window) -> Div {
        let container = div().absolute().inset_0();
        let Decorations::Client { tiling } = window.window_decorations() else { return container };
        if window.is_maximized() || window.is_fullscreen() {
            return container;
        }
        let mut handles = Vec::new();
        let mut add = |enabled, edge, cursor, x: f32, y: f32, w: f32, h: f32| {
            if enabled {
                handles.push(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .h(px(h))
                        .occlude()
                        .cursor(cursor)
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            window.start_window_resize(edge);
                        }),
                );
            }
        };
        use CursorStyle::{
            ResizeLeftRight as Horizontal, ResizeUpDown as Vertical, ResizeUpLeftDownRight as Diagonal,
            ResizeUpRightDownLeft as Other,
        };
        use ResizeEdge::*;
        for (i, Leaf { x, y, w, h, .. }) in [self.deck, self.face].into_iter().enumerate() {
            let top = !tiling.top && (!self.folded || i == 0);
            let left = !tiling.left && (self.folded || i == 0);
            let bottom = !tiling.bottom && (!self.folded || i == 1);
            let right = !tiling.right && (self.folded || i == 1);
            add(top, Top, Vertical, x, y - 3., w, 8.);
            add(bottom, Bottom, Vertical, x, y + h - 5., w, 8.);
            add(left, Left, Horizontal, x - 3., y, 8., h);
            add(right, Right, Horizontal, x + w - 5., y, 8., h);
            add(top && left, TopLeft, Diagonal, x, y, 17., 17.);
            add(top && right, TopRight, Other, x + w - 17., y, 17., 17.);
            add(bottom && left, BottomLeft, Other, x, y + h - 17., 17., 17.);
            add(bottom && right, BottomRight, Diagonal, x + w - 17., y + h - 17., 17., 17.);
        }
        container.children(handles)
    }
}

/// GPUI implements set_input_region on Wayland. X11 needs the equivalent
/// Shape extension. Keep one connection and update only on geometry changes.
#[derive(Default)]
pub(super) struct InputRegion(Option<(RustConnection, u32)>);

impl InputRegion {
    pub fn new(window: &Window) -> Self {
        let id = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xlib(h)) => h.window as u32,
            Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
            _ => return Self::default(),
        };
        Self(x11rb::connect(None).ok().map(|(conn, _)| (conn, id)))
    }

    pub fn sync(&self, layout: Layout, window: &mut Window) {
        let inset = px(if layout.floating { EDGE } else { 0. });
        if window.client_inset() != Some(inset) {
            window.set_client_inset(inset);
            // GPUI sends Wayland window geometry on configure and resize.
            // Publish the shadow inset now, before the first hinge resize.
            if layout.floating && wayland(window) {
                window.resize(window.viewport_size());
            }
        }
        let region = layout.floating.then(|| layout.region());
        if let Some((conn, id)) = &self.0 {
            if let Some(region) = region {
                let rects = region
                    .iter()
                    .map(|r| {
                        let scaled = |value: Pixels| (f32::from(value) * layout.scale).round() as i16;
                        xproto::Rectangle {
                            x: scaled(r.left()),
                            y: scaled(r.top()),
                            width: (scaled(r.right()) - scaled(r.left())) as u16,
                            height: (scaled(r.bottom()) - scaled(r.top())) as u16,
                        }
                    })
                    .collect::<Vec<_>>();
                let _ = conn.shape_rectangles(
                    shape::SO::SET,
                    shape::SK::INPUT,
                    xproto::ClipOrdering::UNSORTED,
                    *id,
                    0,
                    0,
                    &rects,
                );
            } else {
                let _ = conn.shape_mask(shape::SO::SET, shape::SK::INPUT, *id, 0, 0, x11rb::NONE);
            }
            let _ = conn.flush();
        } else {
            window.set_input_region(region.as_deref());
        }
    }
}

pub(super) fn grip(el: Div) -> Div {
    el.on_mouse_down(MouseButton::Left, |event, window, _| {
        if matches!(window.window_decorations(), Decorations::Client { .. }) {
            if event.click_count == 2 && window.window_controls().maximize {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        }
    })
    .on_mouse_down(MouseButton::Right, |event, window, _| {
        if window.window_controls().window_menu {
            window.show_window_menu(event.position);
        }
    })
}

impl Dashboard {
    /// Only resize a floating window. Tiling, maximization and the work area
    /// stay under the window manager's control. Preserve the current height.
    pub(super) fn fold_width(&self, window: &Window, cx: &App) -> Option<Pixels> {
        // Some Wayland compositors switch tiled windows to server decorations.
        // GPUI then hides the tiling flags, and resize() would shrink the
        // surface inside the assigned tile. On X11 the WM decides each resize.
        let compositor_sized = !self.layout.floating && (self.layout.client || wayland(window));
        if self.pending.is_some()
            || !window.is_resizable()
            || window.is_maximized()
            || window.is_fullscreen()
            || compositor_sized
        {
            return None;
        }
        if self.layout.folded {
            FoldOrigin::capture(window, cx)?.restore(self.folded_from)
        } else {
            Some(px(self.layout.face.w + 2. * EDGE).clamp(px(540.), px(760.)))
        }
    }

    pub(super) fn toggle_fold(&mut self, window: &mut Window, cx: &Context<Self>) {
        let Some(width) = self.fold_width(window, cx) else { return };
        let before = window.viewport_size();
        let target = size(width, before.height);
        if !self.layout.folded {
            self.folded_from = FoldOrigin::capture(window, cx);
        }
        if wayland(window) && width > before.width {
            // GPUI sends the geometry before resizing the buffer. Finish the
            // current input frame first so Wayland cannot clip the wider
            // geometry to the old buffer when a focused control is repainted.
            window.on_next_frame(move |window, cx| {
                window
                    .spawn(cx, async move |cx| {
                        let _ = cx.update(|window, _| {
                            if window.viewport_size() == before && Layout::measure(window).floating {
                                window.resize(target);
                            }
                        });
                    })
                    .detach();
            });
        } else {
            window.resize(target);
        }
    }

    pub(super) fn brand(&self) -> Div {
        let (width, type_size) = if self.layout.folded {
            (31., 21.)
        } else if self.layout.deck.w < 270. {
            (35., 25.)
        } else {
            (44., 30.)
        };
        let wordmark = strong(super::NAME)
            .font_family(DISPLAY)
            .font_weight(gpui::FontWeight::BOLD)
            .text_size(px(type_size))
            .line_height(px(38.))
            .text_color(gpui::white())
            .truncate();
        #[cfg(test)]
        let wordmark = if *super::flow::desktop::SAMPLE {
            column()
                .child(wordmark.line_height(px(type_size + 2.)))
                .child(super::controls::legend("SAMPLE DATA", gpui::white()))
        } else {
            wordmark
        };
        grip(
            row()
                .gap(px(if self.layout.folded { 8. } else { 11. }))
                .h_full()
                .flex_1()
                .min_w(px(0.))
                .child(self.art.brand(width))
                .child(wordmark),
        )
    }

    fn window_buttons(&self, left: bool, window: &Window, cx: &Context<Self>) -> Div {
        if !self.layout.client {
            return row();
        }
        let layout = cx.button_layout().unwrap_or_else(WindowButtonLayout::linux_default);
        let buttons = if left { layout.left } else { layout.right };
        let controls = window.window_controls();
        let mut group = row().gap(px(2.)).flex_none();
        for key in buttons.into_iter().flatten() {
            let (label, icon, action) = match key {
                WindowButton::Minimize if controls.minimize => {
                    ("Minimize", Icon::Minus, Action::Minimize)
                }
                WindowButton::Maximize if controls.maximize && window.is_maximized() => {
                    ("Restore window", Icon::Restore, Action::Zoom)
                }
                WindowButton::Maximize if controls.maximize => {
                    ("Maximize", Icon::Maximize, Action::Zoom)
                }
                WindowButton::Close => ("Close window", Icon::Close, Action::CloseWindow),
                _ => continue,
            };
            let ink = if self.layout.folded { gpui::white() } else { self.palette.muted };
            let hover =
                if key == WindowButton::Close { gpui::rgb(0xeb5263).into() } else { ink.opacity(0.15) };
            group = group.child(
                self.button(key.id(), label, action, cx)
                    .size(px(30.))
                    .justify_center()
                    .rounded_full()
                    .hover(move |s| s.bg(hover))
                    .focus_visible(move |s| s.border_color(ink))
                    .child(icon.draw(16., ink)),
            );
        }
        group
    }

    pub(super) fn header(&self, window: &Window, cx: &Context<Self>) -> Div {
        let folded = self.layout.folded;
        let mut bar =
            row().w_full().flex_none().gap(px(3.)).child(self.window_buttons(true, window, cx));
        if folded {
            bar = bar.h_full();
            if self.page == Page::Drives && !self.help {
                bar = bar.child(self.brand());
            } else {
                let mark = row().h_full().flex_none().child(self.art.brand(31.));
                #[cfg(test)]
                let mark = mark.when(*super::flow::desktop::SAMPLE, |el| {
                    el.gap(px(4.)).child(
                        super::controls::legend("SAMPLE\nDATA", gpui::white())
                            .line_height(px(13.))
                            .text_center(),
                    )
                });
                bar = bar.child(grip(mark)).child(self.breadcrumbs(cx));
            }
            if self.page == Page::Devices && !self.help && self.pending.is_none() {
                bar = bar.child(self.folded_direction(cx));
            }
        } else {
            bar = bar.h(px(if self.compact { 48. } else { 62. })).child(self.breadcrumbs(cx));
        }
        if self.pending.is_none() {
            if !self.help && matches!(self.page, Page::Drives | Page::Devices) {
                if self.report.undo.is_some() {
                    bar = bar.child(self.tool("Undo last batch", Icon::Undo, Action::Undo, cx));
                }
                bar = bar.child(self.tool("Refresh", Icon::Refresh, Action::Refresh, cx));
            }
            if !self.help {
                bar = bar.child(self.tool("Help and appearance", Icon::Help, Action::Help, cx));
            }
        }
        bar.child(self.window_buttons(false, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_preserves_fractional_scale_sizes_but_respects_a_changed_work_area() {
        let source = FoldOrigin {
            display: gpui::DisplayId::new(1),
            scale: 1.5,
            work_width: px(960.),
            width: px(1000.),
        };
        let folded = FoldOrigin { width: px(694.), ..source };
        assert_eq!(folded.restore(Some(source)), Some(px(1000.)));
        let changed = FoldOrigin { scale: 2., ..folded };
        assert_eq!(changed.restore(Some(source)), Some(px(936.)));
        let smaller = FoldOrigin { work_width: px(800.), ..folded };
        assert_eq!(smaller.restore(Some(source)), None);
    }

    #[test]
    fn both_orientations_have_click_through_corners_and_real_hinges() {
        for (w, h) in [(540., 485.), (820., 625.), (836., 485.), (1000., 736.), (1920., 1080.)] {
            let layout = Layout::geometry(w, h, 1.5, true, true);
            let hit = |x, y| layout.region().iter().any(|r| r.contains(&point(px(x), px(y))));
            assert!(!hit(0., 0.) && !hit(w - 1., h - 1.));
            assert!(layout.face.w - 2. * layout.pad() >= 480.);
            for leaf in [layout.deck, layout.face].into_iter().chain(layout.joints()) {
                assert!(hit(leaf.x + leaf.w / 2., leaf.y + leaf.h / 2.));
            }
            if layout.folded {
                assert!(!hit(w / 2., layout.face.y - 4.));
            } else {
                assert!(!hit(layout.face.x - 6., h / 2.));
            }
        }
    }
}
