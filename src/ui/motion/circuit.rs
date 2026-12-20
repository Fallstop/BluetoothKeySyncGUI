//! Monochrome circuit illustration. No raster frames or timer on hidden pages.
use std::{
    f32::consts::{PI, TAU},
    time::Duration,
};

use gpui::{
    Animation, AnimationExt, AnyElement, Bounds, Hsla, LineCap, LineJoin, PathBuilder, PathStyle,
    Pixels, Point, StrokeOptions, Window, canvas, fill, point, prelude::*, px, size,
};

use super::{
    Bridge, Motion, Track, ease,
    geometry::{P, Route},
};
use crate::ui::Palette;

struct Pen<'a> {
    center: Point<Pixels>,
    scale: f32,
    window: &'a mut Window,
    p: Palette,
}

fn ray(angle: f32, radius: f32) -> P {
    let (y, x) = angle.sin_cos();
    point(x * radius, y * radius)
}

impl Pen<'_> {
    fn project(&self, pos: P) -> Point<Pixels> {
        self.center + point(px(pos.x), px(pos.y))
    }

    fn dot(&mut self, pos: P, r: f32, color: Hsla) {
        let origin = self.project(pos) - point(px(r), px(r));
        let bounds = Bounds::new(origin, size(px(2. * r), px(2. * r)));
        self.window.paint_quad(fill(bounds, color).corner_radii(px(r)));
    }

    fn stroke(&mut self, points: impl IntoIterator<Item = P>, width: f32, color: Hsla) {
        let mut path = PathBuilder::default().with_style(PathStyle::Stroke(StrokeOptions {
            line_width: width,
            line_join: LineJoin::Round,
            line_cap: LineCap::Round,
            ..Default::default()
        }));
        for (i, at) in points.into_iter().enumerate() {
            if i == 0 {
                path.move_to(self.project(at));
            } else {
                path.line_to(self.project(at));
            }
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, color);
        }
    }

    fn grid(&mut self, width: f32) {
        let pitch = (12. * self.scale).round();
        let columns = ((width * 0.5 - 5.) / pitch) as i32;
        for x in -columns..=columns {
            for y in -3_i32..=3 {
                if x.abs() < 4 || (x.abs() > columns - 2 && y.abs() > 1) {
                    continue;
                }
                let at = point(x as f32 * pitch, y as f32 * pitch);
                self.dot(at, 0.83, self.p.ink.opacity(0.17));
            }
        }
    }

    fn track(&mut self, width: f32, index: usize, track: Track) {
        let s = self.scale;
        let route = Route::new(index, width, s);
        let ink = self.p.ink;
        let line = ink.opacity(0.18 + 0.35 * track.weight);
        self.stroke(route.points[..6].iter().copied(), 1.22, line);
        self.stroke(route.points[6..].iter().copied(), 1.22, line);
        let mut arrival = [0_f32; 2];
        for k in 0..2 {
            let phase = (track.position + k as f32 * (0.45 + 0.021 * index as f32)).fract();
            let dist = phase * route.length;
            let at = route.at(dist);
            let fade = ease((at.x.abs() / s - 42.) / 15.) * ease(dist.min(route.length - dist) / 10.);
            if fade < 0.001 {
                continue;
            }
            let alpha = fade * track.weight.sqrt();
            let color = ink.opacity(alpha);
            let factor = track.speed.clamp(-1., 1.);
            let length = [[9., 14.], [17., 5.], [21., 16.], [6., 13.], [11., 6.]][index][k];
            let tail = dist - factor * length * s;
            let socket = if at.x < 0. { 5 } else { 6 };
            let tail = if at.x * factor > 0. {
                let limit = route.socket(socket);
                if at.x < 0. { tail.min(limit) } else { tail.max(limit) }
            } else {
                tail
            };
            let thickness = (2.2 + 1.6 * track.weight) * s;
            self.stroke(route.segment(tail, dist), thickness, color);
            self.dot(at, thickness * 0.55, color);
            if (index + k).is_multiple_of(2) && factor.abs() > 0.2 {
                let trailing = route.at(tail - factor * 6.5 * s);
                if trailing.x.abs() > 43. * s {
                    self.dot(trailing, 1.45 * s, ink.opacity(alpha * 0.85));
                }
            }
            for (j, d) in [dist, route.length - dist].into_iter().enumerate() {
                arrival[j] = arrival[j].max(ease(1. - d / 32.) * track.weight);
            }
        }
        for (j, at) in [route.points[0], route.points[11]].into_iter().enumerate() {
            let r = s * (1.75 + 0.95 * arrival[j]);
            self.dot(at, r, ink.opacity(0.36 + 0.64 * track.weight));
        }
    }

    fn dial(&mut self, motion: &Motion) {
        let s = self.scale;
        let hover = motion.hover.position.clamp(0., 1.);
        let settle = if motion.state == Bridge::Done {
            ease(motion.elapsed / 0.23) * (1. - ease((motion.elapsed - 0.23) / 0.5))
        } else {
            0.
        };
        let rotating = (motion.turn.velocity.abs() / 7.).clamp(0., 1.);
        for i in 0..48 {
            let phase = i as f32 / 48.;
            let a = phase * TAU;
            let highlight = ((phase - motion.dial) * TAU * 2.).cos().max(0.).powi(5);
            let major = i % 6 == 0;
            let radius = 31. + 1.4 * hover + 1.8 * settle;
            let length = if major { 5.4 } else { 2.6 } + 2.5 * highlight + 2. * rotating;
            let ink = self.p.ink.opacity(if major { 0.94 } else { 0.31 + 0.6 * highlight });
            self.stroke([ray(a, radius * s), ray(a, (radius + length) * s)], 1.28, ink);
        }
        let radius = (26. + hover * 1.6 + settle - rotating * 1.5) * s;
        self.dot(point(0., 0.), radius, self.p.ink);
        if motion.state == Bridge::Done {
            self.check(motion.elapsed);
        } else {
            self.arrows(motion);
        }
    }

    fn check(&mut self, elapsed: f32) {
        let a = point(-9. * self.scale, 0.);
        let b = point(-3. * self.scale, 6. * self.scale);
        let c = point(10. * self.scale, -7. * self.scale);
        let t = ease((elapsed - 0.06) / 0.4);
        let mix = |a: P, b: P, t: f32| point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        if t > 0.33 {
            self.stroke([a, b, mix(b, c, (t - 0.33) / 0.67)], 3.1 * self.scale, self.p.paper);
        } else if t > 0. {
            self.stroke([a, mix(a, b, t / 0.33)], 3.1 * self.scale, self.p.paper);
        }
    }

    fn arrows(&mut self, motion: &Motion) {
        let split = motion.split.position.clamp(0., 1.);
        let (sin, cos) = (motion.turn.position * PI).sin_cos();
        let hover = motion.hover.position * (1. - split);
        let s = self.scale;
        for dir in [1., -1.] {
            let progress = if dir > 0. { 1. } else { split };
            if progress <= 0.005 {
                continue;
            }
            let rotate = |x: f32, y: f32| {
                let x = x * progress + hover * 1.8;
                let y = y - 4.6 * split;
                point((cos * x - sin * y) * dir * s, (sin * x + cos * y) * dir * s)
            };
            let width = s * (3. - 0.6 * split);
            let head = 9. - split * 4.;
            let color = self.p.paper.opacity(progress);
            self.stroke([rotate(-10., 0.), rotate(10., 0.)], width, color);
            self.stroke(
                [rotate(10. - head, -head), rotate(10., 0.), rotate(10. - head, head)],
                width,
                color,
            );
        }
    }
}

impl Motion {
    pub(in crate::ui) fn drawing(self, p: Palette) -> AnyElement {
        let face = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let width = f32::from(bounds.size.width);
                let scale = if bounds.size.height > px(75.) { 1. } else { 0.77 };
                let mut pen = Pen { center: bounds.center(), scale, window, p };
                pen.grid(width);
                for (i, track) in self.tracks.into_iter().enumerate() {
                    pen.track(width, i, track);
                }
                pen.dial(&self);
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        if self.running {
            let interaction =
                self.turn.velocity.abs() + self.split.velocity.abs() + self.hover.velocity.abs();
            let fps = if interaction > 0.06 || self.elapsed < 0.7 { 60. } else { 30. };
            face.with_animation(
                "circuit-clock",
                Animation::new(Duration::from_secs(60)).repeat().with_max_fps(fps),
                |face, _| face,
            )
            .into_any_element()
        } else {
            face.into_any_element()
        }
    }
}
