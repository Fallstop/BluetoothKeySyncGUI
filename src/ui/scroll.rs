//! Keep keyboard focus visible even when the list is taller than the window.
use gpui::{
    Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, ScrollHandle, Window, canvas, fill,
    point, prelude::*, px, size,
};

use super::{Dashboard, Page};

struct Bar {
    left: f32,
    top: f32,
    height: f32,
    extent: f32,
    thumb: f32,
    offset: f32,
}

impl Bar {
    fn measure(list: &ScrollHandle) -> Option<Self> {
        let bounds = list.bounds();
        let extent = f32::from(list.max_offset().y);
        let height = f32::from(bounds.size.height);
        if extent < 1. || height <= 24. {
            return None;
        }
        let thumb = (height * height / (height + extent)).max(24.);
        let offset = (-f32::from(list.offset().y) / extent).clamp(0., 1.) * (height - thumb);
        Some(Self {
            left: f32::from(bounds.right()) + 7.,
            top: bounds.top().into(),
            height,
            extent,
            thumb,
            offset,
        })
    }

    fn scroll(&self, list: &ScrollHandle, y: f32) {
        let fraction = ((y - self.top) / (self.height - self.thumb)).clamp(0., 1.);
        list.set_offset(point(px(0.), px(-fraction * self.extent)));
    }
}

impl Dashboard {
    pub(super) fn prepare_rows(&mut self, cx: &Context<Self>) {
        let report = &self.report;
        let count = match self.page {
            Page::Drives => self.drives.len() + 1,
            Page::Nearby(_) => self.search.as_ref().map_or(0, |s| s.items.len()),
            Page::Devices => {
                report.pairs.len()
                    + report.suggestions.len()
                    + report.windows_only.len()
                    + report.linux_only.len()
            }
            _ => 0,
        };
        self.rows.resize_with(count, || {
            std::array::from_fn(|_| cx.focus_handle().tab_index(0).tab_stop(true))
        });
    }

    pub(super) fn reveal_focus(&self, window: &Window, cx: &mut Context<Self>) {
        if let Some(row) =
            self.rows.iter().position(|buttons| buttons.iter().any(|f| f.is_focused(window)))
        {
            let header = if self.page == Page::Drives { 2 } else { 0 };
            self.scroll.scroll_to_item(row + header);
            cx.notify();
        }
    }

    pub(super) fn scrollbar(&self) -> impl IntoElement + use<> {
        let list = self.scroll.clone();
        let color = self.palette.muted.opacity(0.52);
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                if let Some(bar) = Bar::measure(&list) {
                    let origin = point(px(bar.left), px(bar.top + bar.offset));
                    let bounds = Bounds::new(origin, size(px(4.), px(bar.thumb)));
                    window.paint_quad(fill(bounds, color).corner_radii(px(2.)));
                }
            },
        )
        .absolute()
        .inset_0()
    }

    pub(super) fn press_scroll(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragging = None;
        let Some(bar) = Bar::measure(&self.scroll) else { return };
        let x = f32::from(event.position.x);
        let y = f32::from(event.position.y);
        if (x - bar.left - 2.).abs() > 8. || !(bar.top..=bar.top + bar.height).contains(&y) {
            return;
        }
        let distance = y - bar.top - bar.offset;
        if (0. ..=bar.thumb).contains(&distance) {
            self.dragging = Some(distance);
        } else {
            bar.scroll(&self.scroll, y - bar.thumb * 0.5);
            self.dragging = Some(bar.thumb * 0.5);
        }
        cx.notify();
    }

    pub(super) fn drag_scroll(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = None;
        }
        if let Some(offset) = self.dragging
            && let Some(bar) = Bar::measure(&self.scroll)
        {
            bar.scroll(&self.scroll, f32::from(event.position.y) - offset);
            cx.notify();
        }
    }
}
