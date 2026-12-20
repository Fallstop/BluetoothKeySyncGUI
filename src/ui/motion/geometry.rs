use gpui::{Point, point};

pub(super) type P = Point<f32>;

/// A printed trace from the Windows end to Linux. Use cumulative path length
/// so the head and tail of a long mark both follow the bevels at constant speed.
#[derive(Clone, Copy)]
pub(super) struct Route {
    pub points: [P; 12],
    lengths: [f32; 12],
    pub length: f32,
}

impl Route {
    pub fn new(index: usize, width: f32, scale: f32) -> Self {
        let row = index as f32 - 2.;
        let edge = (width * 0.5 - 6.).max(140. * scale);
        let hub = 43. * scale;
        let inner = row * 6. * scale;
        let outer = row * 16. * scale;
        // Outer paths branch earlier, leaving the two inner traces clear.
        let lead = (37. - row.abs() * 11.) * scale;
        let bevel = (outer - inner).abs();
        let mut points = [point(0., 0.); 12];
        for (i, (x, y)) in [
            (edge, inner),
            (edge - lead, inner),
            (edge - lead - bevel, outer),
            (hub + lead + bevel, outer),
            (hub + lead, inner),
            (hub, inner),
        ]
        .into_iter()
        .enumerate()
        {
            points[i] = point(-x, y);
            points[11 - i] = point(x, y);
        }
        let mut lengths = [0.; 12];
        for i in 1..points.len() {
            let diff = points[i] - points[i - 1];
            lengths[i] = lengths[i - 1] + diff.x.hypot(diff.y);
        }
        Self { points, lengths, length: lengths[11] }
    }

    pub fn socket(&self, i: usize) -> f32 {
        self.lengths[i]
    }

    pub fn at(&self, distance: f32) -> P {
        let pos = distance.clamp(0., self.length);
        let i = self.lengths.partition_point(|l| *l < pos).clamp(1, 11);
        let t = (pos - self.lengths[i - 1]) / (self.lengths[i] - self.lengths[i - 1]).max(0.001);
        let a = self.points[i - 1];
        let diff = self.points[i] - a;
        point(a.x + diff.x * t, a.y + diff.y * t)
    }

    pub fn segment(&self, from: f32, to: f32) -> impl Iterator<Item = P> + '_ {
        let a = from.min(to);
        let b = from.max(to);
        std::iter::once(self.at(a))
            .chain(
                self.points
                    .iter()
                    .zip(&self.lengths)
                    .filter_map(move |(p, &s)| (s > a && s < b).then_some(*p)),
            )
            .chain(std::iter::once(self.at(b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_mirrored_and_marks_stay_on_their_paths() {
        for (w, scale) in [(306., 1.), (312., 0.75), (456., 1.), (628., 1.)] {
            for i in 0..5 {
                let route = Route::new(i, w, scale);
                assert!(route.points.windows(2).all(|p| p[1].x >= p[0].x));
                let mut last = route.at(0.);
                for step in 1..=500 {
                    let d = step as f32 / 500. * route.length;
                    let pos = route.at(d);
                    let opposite = route.at(route.length - d);
                    assert!((pos.x + opposite.x).abs() < 0.001);
                    assert!((pos.y - opposite.y).abs() < 0.001);
                    let delta = pos - last;
                    assert!(delta.x.hypot(delta.y) <= route.length / 500. + 0.001);
                    last = pos;
                }
            }
        }
    }
}
