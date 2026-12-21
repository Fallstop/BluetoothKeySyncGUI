use gpui::{
    Animation, AnimationExt, AnyElement, Background, Bounds, Hsla, LineCap, LineJoin, PathBuilder,
    PathStyle, Pixels, Point, RenderImage, StrokeOptions, Transformation, Window, canvas, fill, point,
    prelude::*, px, radians, rgb, size,
};
use std::{
    f32::consts::{FRAC_PI_2, PI, TAU},
    sync::Arc,
    time::Duration,
};

use super::{Motion, Signal};
use crate::ui::{
    art::{Artwork, Icon},
    theme::{GOLD, MINT},
};

// The 161-unit key artwork has an optical centre three units above the
// centre of the SVG. Reserve the switch in screen pixels before scaling.
const CAP_HALF: f32 = 76.;

fn fit(width: f32, height: f32, diameter: f32) -> (f32, f32) {
    let scale = (width / 252.).min((height - diameter) / 424.).clamp(0.15, 1.24);
    // Centre each cap in the free space on its side. Limit the length of
    // the contacts on very tall, narrow displays.
    let spread = ((height + diameter) / (4. * scale)).min(242.);
    (scale, spread)
}

struct Stage<'a> {
    center: Point<Pixels>,
    scale: f32,
    spread: f32,
    rim: f32,
    window: &'a mut Window,
}

impl Stage<'_> {
    fn at(&self, x: f32, y: f32) -> Point<Pixels> {
        self.center + point(px(x * self.scale), px(y * self.scale))
    }

    fn block(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: impl Into<Background>) {
        let bounds =
            Bounds::new(self.at(x - w / 2., y - h / 2.), size(px(w * self.scale), px(h * self.scale)));
        self.window.paint_quad(fill(bounds, color).corner_radii(px(r * self.scale)));
    }

    fn line(&mut self, points: &[(f32, f32)], width: f32, color: Hsla) {
        let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width * self.scale,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Default::default()
        }));
        for (i, &(x, y)) in points.iter().enumerate() {
            if i == 0 {
                path.move_to(self.at(x, y));
            } else {
                path.line_to(self.at(x, y));
            }
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, color);
        }
    }

    fn rest(&self, motion: Motion) -> f32 {
        self.spread + 5. * (motion.hover.position - motion.engage.position)
    }

    fn key(&mut self, image: Arc<RenderImage>, side: f32, motion: Motion) {
        // Separate tracks on the way past each other. The key at the back
        // recedes more, so the two solid caps never morph into one another.
        let phase = motion.travel();
        let crossing = (4. * phase * (1. - phase)).max(0.);
        let inner = self.rim + 8.;
        let lane = (130. - inner) / 2.;
        let passing = lane / if side < 0. { 114. } else { 104. };
        let scale = (1. - 0.23 * motion.lift) * (1. - crossing * (1. - passing));
        let x = side * (inner + lane) * crossing;
        let rest = self.rest(motion) + 19. * motion.lift;
        let press = motion.pressure[usize::from(side > 0.)].position;
        let y = side * (1. - phase * 2.) * rest + 8. * press + 3. * scale;
        let (w, h) = (222. * scale, 161. * scale);
        let bounds =
            Bounds::new(self.at(x - w / 2., y - h / 2.), size(px(w * self.scale), px(h * self.scale)));
        let _ = self.window.paint_image(bounds, bounds, Default::default(), image, 0, false);
        if press > 0.08 && crossing < 0.1 {
            let ink: Hsla = rgb(if side < 0. { 0xc0e6ff } else { GOLD }).into();
            for sign in [-1., 1.] {
                for dy in [-1., 0., 1.] {
                    let start = x + sign * 107.;
                    let end = start + sign * (3. + 9. * press);
                    self.line(
                        &[(start, y + dy * 7.), (end, y + dy * 13.)],
                        2.6,
                        ink.opacity(press.min(1.)),
                    );
                }
            }
        }
    }

    // A single line of contacts leads into the switch from each key. The
    // moving highlight follows the same source and destination as the labels.
    fn contacts(&mut self, motion: Motion) {
        let rim = self.rim;
        let visibility = (2. * motion.travel() - 1.).clamp(-1., 1.).powi(4);
        let gap = self.rest(motion) - CAP_HALF - rim;
        // The count stays fixed during a tap. Distribute the lights across
        // the gap so neither endpoint clips a light at fractional scales.
        let count = ((self.spread - CAP_HALF - rim) / 12.).round().max(2.) as usize;
        for side in [-1., 1.] {
            let windows = (side < 0.) != motion.reverse;
            let ink: Hsla = rgb(match motion.signal {
                Signal::Done => MINT,
                Signal::Warning => 0xff9372,
                _ if windows => 0xaccfff,
                _ => GOLD,
            })
            .into();
            for i in 1..=count {
                let t = i as f32 / (count + 1) as f32;
                let y = side * (rim + gap * t);
                let travel = if motion.signal == Signal::Both { t } else { 0.5 + side * t * 0.5 };
                let phase = (motion.clock - travel).rem_euclid(1.);
                let glow = match motion.signal {
                    Signal::Done => 0.85,
                    Signal::Warning | Signal::Locked => 0.,
                    _ => (1. - phase * 6.).max(0.),
                };
                self.block(0., y, 4., 5., 2., ink.opacity(visibility * (0.42 + 0.58 * glow)));
            }
        }
    }
}

impl Motion {
    pub(in crate::ui) fn switch_icon(self, size: f32, ink: Hsla) -> gpui::Svg {
        let angle = FRAC_PI_2 - PI * self.travel();
        Icon::Swap.draw(size, ink).with_transformation(Transformation::rotate(radians(angle)))
    }

    pub(in crate::ui) fn indicator(self, size: f32) -> gpui::Svg {
        let (icon, angle, ink) = match self.signal {
            Signal::Bluetooth => (Icon::Bluetooth, 0., 0xc4d4ff),
            Signal::Busy => (Icon::Refresh, self.clock * TAU, 0xffffff),
            Signal::Done => (Icon::Check, 0., MINT),
            Signal::Warning => (Icon::Warning, 0., 0xff9372),
            Signal::Locked => (Icon::Lock, 0., GOLD),
            Signal::Send => (Icon::Right, FRAC_PI_2, 0xffffff),
            Signal::Both => (Icon::Swap, FRAC_PI_2, 0xffffff),
        };
        icon.draw(size, rgb(ink).into()).with_transformation(Transformation::rotate(radians(angle)))
    }

    pub(in crate::ui) fn drawing(self, art: &Artwork, diameter: f32) -> AnyElement {
        let windows = art.windows.clone();
        let linux = art.linux.clone();
        let view = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let w = f32::from(bounds.size.width);
                let h = f32::from(bounds.size.height);
                let (scale, spread) = fit(w, h, diameter);
                let mut stage = Stage {
                    center: bounds.center(),
                    scale,
                    spread,
                    rim: diameter / (2. * scale),
                    window,
                };
                let light = gpui::white();
                let gx = ((w / 2. - 9.) / 16.) as i32;
                let gy = ((h / 2. - 5.) / 16.) as i32;
                for i in -gx..=gx {
                    for j in -gy..=gy {
                        let c = stage.center + point(px(16. * i as f32), px(16. * j as f32));
                        stage.window.paint_quad(fill(
                            Bounds::new(c, size(px(1.4), px(1.4))),
                            light.opacity(0.15),
                        ));
                    }
                }
                for s in [-1., 1.] {
                    for t in [-1., 1.] {
                        let x = s * 107.;
                        let y = t * (spread + 53.);
                        stage.line(&[(x - 4., y), (x + 4., y)], 1.4, light.opacity(0.56));
                        stage.line(&[(x, y - 4.), (x, y + 4.)], 1.4, light.opacity(0.56));
                    }
                }
                stage.contacts(self);
                stage.key(windows, -1., self);
                stage.key(linux, 1., self);
            },
        )
        .size_full()
        .flex_1()
        .min_h(px(0.));
        if self.running {
            let fps = if self.moving() { 60. } else { 20. };
            view.with_animation(
                "mechanism-clock",
                Animation::new(Duration::from_secs(60)).repeat().with_max_fps(fps),
                |el, _| el,
            )
            .into_any_element()
        } else {
            view.into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_clear_the_switch_and_terminals_across_window_sizes() {
        // Canvas sizes after the header, two terminals and casing are laid out.
        for width in [176., 228., 282.] {
            for (height, diameter) in [(300., 52.), (394., 64.), (518., 64.), (900., 64.)] {
                let (scale, spread) = fit(width, height, diameter);
                let inner = (spread - CAP_HALF) * scale - diameter / 2.;
                let outer = height / 2. - (spread + CAP_HALF) * scale;
                // Leave room for the spring and a press at the same time.
                assert!(inner > 13. * scale + 6.);
                assert!(outer > 13. * scale + 6.);
                if spread < 242. {
                    assert!((inner - outer).abs() < 0.01);
                }
            }
        }
    }
}
