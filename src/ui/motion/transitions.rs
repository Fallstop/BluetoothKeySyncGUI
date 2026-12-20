use std::f32::consts::PI;

use crate::Direction;
use gpui::{
    AnimationExt, AnyElement, Div, Hsla, SpringAnimation, SpringConfig, SpringPlayback, Transformation,
    Window, prelude::*, px, radians, size,
};

use super::{TURN, ease};
use crate::ui::{Dashboard, Icon, Page, controls::row};

impl Dashboard {
    fn playback(&self) -> SpringPlayback {
        if self.reduced { SpringPlayback::Completed } else { SpringPlayback::Running }
    }

    pub(in crate::ui) fn turn_arrow(&self, index: usize, target: Direction, ink: Hsla) -> AnyElement {
        let angle = f32::from(target == Direction::ToWindows);
        let spring = SpringAnimation::new(TURN).to(angle).playback(self.playback());
        Icon::Right
            .draw(17., ink)
            .with_spring(("route", index), spring, |icon, t| {
                icon.with_transformation(Transformation::rotate(radians(PI * t)))
            })
            .into_any_element()
    }

    pub(in crate::ui) fn checkbox(&self, index: usize, selected: bool) -> AnyElement {
        let p = self.palette;
        let spring = SpringAnimation::new(SpringConfig::new(460., 30., 1.))
            .to(f32::from(selected))
            .playback(self.playback());
        row()
            .size(px(20.))
            .border_1()
            .justify_center()
            .rounded(px(6.))
            .border_color(if selected { p.ink } else { p.muted })
            .with_spring(("check", index), spring, move |outer, value| {
                let scale = value.clamp(0., 1.08);
                outer.bg(p.ink.opacity(value.clamp(0., 1.))).child(
                    Icon::Check.draw(15., p.paper).with_transformation(
                        Transformation::scale(size(scale, scale)).with_alpha(ease(value)),
                    ),
                )
            })
            .into_any_element()
    }

    pub(in crate::ui) fn present_page(&self, page: Div, window: &Window) -> Div {
        if self.reduced || !window.is_window_active() {
            return page;
        }
        let t = self.page_opened.elapsed().as_secs_f32();
        let listing = self.page == Page::Devices && !self.help;
        let duration = if listing { 0.36 } else { 0.23 };
        if t < duration {
            window.request_animation_frame();
        }
        let remaining = (1. - t / 0.23).max(0.).powi(3);
        if remaining == 0. {
            return page;
        }
        let lift = if listing { 0. } else { 7. };
        page.relative().top(px(lift * remaining)).opacity(1. - 0.32 * remaining)
    }

    pub(in crate::ui) fn present_row(&self, row: Div, index: usize) -> Div {
        if self.reduced || !self.motion.running {
            return row;
        }
        let delay = index.min(7) as f32 * 0.018;
        let t = self.page_opened.elapsed().as_secs_f32() - delay;
        if t >= 0.22 {
            return row;
        }
        let remaining = (1. - (t / 0.22).max(0.)).powi(3);
        row.relative().left(px(8. * remaining)).opacity(1. - 0.48 * remaining)
    }
}
