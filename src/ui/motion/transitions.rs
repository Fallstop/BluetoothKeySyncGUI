use gpui::{
    AnimationExt, AnyElement, BoxShadow, Div, ElementId, Hsla, SpringAnimation, SpringConfig,
    SpringPlayback, Transformation, Window, div, prelude::*, px, radians, rgb, size,
};

use super::ease;
use crate::ui::{Dashboard, Icon, Page, controls::row};

const RISE: f32 = 0.20;
const INTERVAL: f32 = 0.012;
const STAGGER: usize = 7;

// Smooth acceleration over the first few frames and a longer deceleration.
// Normalized time keeps the last row in step with the page's redraw budget.
fn remaining(elapsed: f32) -> f32 {
    let t = (elapsed / RISE).clamp(0., 1.);
    (1. - t).powi(3) * (1. + 3. * t)
}

impl Dashboard {
    fn playback(&self) -> SpringPlayback {
        if self.reduced { SpringPlayback::Completed } else { SpringPlayback::Running }
    }

    pub(in crate::ui) fn toggle(&self, id: impl Into<ElementId>, on: bool) -> AnyElement {
        let p = self.palette;
        let spring = SpringAnimation::new(SpringConfig::new(510., 40., 1.))
            .to(f32::from(on))
            .playback(self.playback());
        let thumb = div()
            .relative()
            .size(px(17.))
            .rounded_full()
            .bg(gpui::white())
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), gpui::black().opacity(0.23)).blur_radius(px(2.)),
            ])
            .with_spring(id, spring, |knob, t| knob.left(px(18. * t)));
        row()
            .w(px(43.))
            .h(px(25.))
            .px(px(4.))
            .flex_none()
            .rounded_full()
            .bg(if on { rgb(crate::ui::theme::BLUE).into() } else { p.muted.opacity(0.62) })
            .shadow(vec![BoxShadow::new(px(0.), px(1.), gpui::black().opacity(0.16)).inset()])
            .child(thumb)
            .into_any_element()
    }

    // Each button owns its mark. Keep its box and label stationary while
    // the new glyph settles, even if the user immediately changes targets.
    pub(in crate::ui) fn route_mark(
        &self,
        icon: Icon,
        selected: bool,
        ink: Hsla,
        width: f32,
    ) -> impl IntoElement + use<> {
        let spring = SpringAnimation::new(SpringConfig::new(540., 35., 1.))
            .to(f32::from(selected))
            .playback(self.playback());
        let mark = if selected { Icon::Check } else { icon };
        mark.draw(width, ink).with_spring("route-mark", spring, move |el, t| {
            let remaining = if selected { 1. - t } else { t };
            let scale = 1. - 0.45 * remaining;
            el.with_transformation(
                Transformation::scale(size(scale, scale)).with_rotation(radians(-0.4 * remaining)),
            )
        })
    }

    pub(in crate::ui) fn checkbox(&self, index: usize, selected: bool) -> AnyElement {
        let p = self.palette;
        let spring = SpringAnimation::new(SpringConfig::new(500., 35., 1.))
            .to(f32::from(selected))
            .playback(self.playback());
        row()
            .size(px(20.))
            .border_1()
            .justify_center()
            .rounded(px(6.))
            .border_color(if selected { p.accent } else { p.muted })
            .with_spring(("check", index), spring, move |outer, value| {
                let scale = value.clamp(0., 1.08);
                outer.bg(p.accent.opacity(value.clamp(0., 1.))).child(
                    Icon::Check.draw(15., p.paper).with_transformation(
                        Transformation::scale(size(scale, scale)).with_alpha(ease(value)),
                    ),
                )
            })
            .into_any_element()
    }

    // The result settles with the panel and never restarts on hover or focus.
    pub(in crate::ui) fn result_mark(&self, icon: gpui::Svg) -> gpui::Svg {
        let elapsed = self.page_opened.elapsed().as_secs_f32();
        if !self.motion.active || elapsed >= RISE {
            return icon;
        }
        let rest = remaining(elapsed);
        let scale = 1. - 0.32 * rest;
        icon.with_transformation(Transformation::scale(size(scale, scale)).with_alpha(1. - rest))
    }

    pub(in crate::ui) fn present_page(&self, page: Div, window: &Window) -> Div {
        if self.reduced || !window.is_window_active() {
            return page;
        }
        let t = self.page_opened.elapsed().as_secs_f32();
        let listing =
            matches!(self.page, Page::Devices | Page::Drives | Page::Configuration(_)) && !self.help;
        let duration = if listing { RISE + STAGGER as f32 * INTERVAL } else { RISE };
        if t < duration {
            window.request_animation_frame();
        }
        let remaining = remaining(t);
        if remaining == 0. {
            return page;
        }
        let lift = if listing { 0. } else { 6. };
        page.relative().top(px(lift * remaining)).opacity(1. - 0.23 * remaining)
    }

    pub(in crate::ui) fn present_row(&self, row: Div, index: usize) -> Div {
        if self.reduced || !self.motion.active {
            return row;
        }
        let delay = index.min(STAGGER) as f32 * INTERVAL;
        let t = self.page_opened.elapsed().as_secs_f32() - delay;
        if t >= RISE {
            return row;
        }
        let remaining = remaining(t);
        row.relative().left(px(7. * remaining)).opacity(1. - 0.36 * remaining)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_ease_from_rest_and_finish_before_redraws_stop() {
        assert_eq!(remaining(-INTERVAL), 1.);
        assert_eq!(remaining(0.), 1.);
        assert_eq!(remaining(RISE), 0.);
        assert_eq!(remaining(1.), 0.);
        assert!(remaining(0.001) > 0.999);
        assert!(remaining(RISE - 0.001) < 0.001);
        for i in 0..100 {
            let t = i as f32 * RISE / 100.;
            assert!(remaining(t) >= remaining(t + RISE / 100.));
        }
    }
}
