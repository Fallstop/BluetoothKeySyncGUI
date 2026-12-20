//! All movement is measured in seconds. Retain the position and velocity of
//! each mark when its route changes, including rapid back-to-back reversals.
mod circuit;
mod geometry;
mod transitions;

use std::time::Instant;

use crate::Direction;
use gpui::{SpringConfig, SpringState, Window};

use super::{Busy, Dashboard, Page};

const TRACKS: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Bridge {
    Drives,
    Switch,
    Progress,
    Done,
}

const TURN: SpringConfig = SpringConfig::new(244., 24., 1.);

#[derive(Clone, Copy)]
struct Track {
    position: f32,
    speed: f32,
    weight: f32,
}

impl Track {
    fn advance(&mut self, dt: f32, period: f32, goal: Self) {
        // Exponential drag and its exact integral. The visible speed goes
        // through zero before the trail changes ends.
        let drag = 0.16;
        let amount = 1. - (-dt / drag).exp();
        let distance = dt * goal.speed + (self.speed - goal.speed) * amount * drag;
        self.position = (self.position + distance / period).rem_euclid(1.);
        self.speed += (goal.speed - self.speed) * amount;
        self.weight += (goal.weight - self.weight) * amount;
    }
}

#[derive(Clone, Copy)]
pub(super) struct Motion {
    last: Option<Instant>,
    pub(super) running: bool,
    state: Bridge,
    elapsed: f32,
    dial: f32,
    turn: SpringState,
    split: SpringState,
    hover: SpringState,
    tracks: [Track; TRACKS],
}

impl Default for Motion {
    fn default() -> Self {
        let positions = [0.24, 0.37, 0.17, 0.31, 0.09];
        Self {
            last: None,
            running: false,
            state: Bridge::Drives,
            elapsed: 0.,
            dial: 0.,
            turn: SpringState::default(),
            split: SpringState::default(),
            hover: SpringState::default(),
            tracks: positions.map(|position| Track { position, speed: 0., weight: 1. }),
        }
    }
}

const PERIODS: [f32; TRACKS] = [11.8, 9.4, 8.7, 12.7, 10.2];

impl Dashboard {
    fn track_goals(&self, state: Bridge, mixed: bool, default: Direction) -> [Track; TRACKS] {
        let mut tracks = self.motion.tracks;
        let showing_selection = state == Bridge::Switch || self.pending == Some(Busy::Saving);
        let mut edits = self
            .queue
            .actions
            .iter()
            .map(|action| action.target)
            .chain(self.queue.settings.iter().map(|e| e.target))
            .chain(self.extras.pairings.iter().map(|_| Direction::ToLinux))
            .chain(self.extras.export.iter().map(|_| Direction::ToWindows));
        let mut pairs = self
            .report
            .pairs
            .iter()
            .filter(|pair| pair.can_sync(self.queue.direction))
            .chain(self.report.suggestions.iter().filter(|p| self.queue.links.contains(&p.link())));
        for (i, track) in tracks.iter_mut().enumerate() {
            // Reuse idle tracks for queued additions without moving the
            // other selected devices to different tracks.
            let link = if showing_selection { pairs.next().map(|p| p.link()) } else { None };
            let target = link
                .filter(|link| self.queue.links.contains(link))
                .map(|link| self.target_of(link))
                .or_else(|| if showing_selection { edits.next() } else { None });
            let mut direction = target.unwrap_or(default);
            (track.weight, track.speed) = match state {
                Bridge::Switch if target.is_some() => (1., 1.),
                Bridge::Switch if link.is_some() => (0.16, 0.),
                Bridge::Switch => (0.45, 0.77),
                Bridge::Progress => (1., 1.7),
                Bridge::Done => (0.55, 0.62),
                Bridge::Drives => (0.82, 0.84),
            };
            if mixed && target.is_none() {
                direction = if i % 2 == 0 { Direction::ToLinux } else { Direction::ToWindows };
            }
            if direction == Direction::ToWindows {
                track.speed *= -1.;
            }
        }
        // When the list is longer than the illustration, keep both directions
        // visible even if the first five selected devices go the same way.
        if mixed && (!tracks.iter().any(|t| t.speed < 0.) || !tracks.iter().any(|t| t.speed > 0.)) {
            tracks[0].speed = if tracks.iter().any(|t| t.speed > 0.) { -1. } else { 1. };
            tracks[0].weight = 1.;
        }
        tracks
    }

    pub(super) fn update_motion(&mut self, window: &Window) {
        let state = match (self.pending, self.page, self.help) {
            (Some(_), _, _) => Bridge::Progress,
            (_, Page::Drives, false) => Bridge::Drives,
            (_, Page::Devices, false) => Bridge::Switch,
            (_, Page::Complete, false) => Bridge::Done,
            _ => {
                self.motion.last = None;
                return;
            }
        };
        // An explicit addition has a fixed destination. Show it on the
        // dial without changing the preferred direction of ordinary syncs.
        // Discovery has no source. For Undo, the previous batch controls
        // the illustration even if the user has since changed the selection.
        let (default, mixed) = match (state, self.pending) {
            (Bridge::Done, _) => (self.finished_target, self.finished_mixed),
            (Bridge::Switch, _) | (_, Some(Busy::Saving)) => {
                let target = self
                    .queue
                    .actions
                    .first()
                    .map(|a| a.target)
                    .or_else(|| self.queue.settings.first().map(|e| e.target))
                    .or_else(|| self.queue.links.first().map(|l| self.target_of(*l)))
                    .or_else(|| self.extras.pairings.first().map(|_| Direction::ToLinux))
                    .or_else(|| self.extras.export.as_ref().map(|_| Direction::ToWindows))
                    .unwrap_or(self.queue.direction);
                (target, self.mixed())
            }
            (_, Some(Busy::Restoring)) => {
                let history = self.report.undo.as_ref();
                let linux = history.is_some_and(|h| h.writes(Direction::ToLinux));
                let windows = history.is_some_and(|h| h.writes(Direction::ToWindows));
                (if linux { Direction::ToLinux } else { Direction::ToWindows }, linux && windows)
            }
            _ => (Direction::ToLinux, true),
        };
        let turn = f32::from(default == Direction::ToWindows);
        let split = f32::from(mixed);
        let hover = f32::from(!self.reduced && self.hover_direction && state == Bridge::Switch);
        let goals = self.track_goals(state, mixed, default);
        let now = Instant::now();
        let motion = &mut self.motion;
        motion.running = !self.reduced && window.is_visible() && window.is_window_active();
        let dt = motion.last.map(|t| now.duration_since(t).as_secs_f32().min(0.12));
        if state != motion.state {
            motion.elapsed = 0.;
            motion.state = state;
        }
        if let Some(dt) = dt.filter(|_| motion.running) {
            motion.elapsed += dt;
            motion.turn = TURN.step(motion.turn, turn, dt);
            motion.split = TURN.step(motion.split, split, dt);
            motion.hover = TURN.step(motion.hover, hover, dt);
            for ((track, goal), period) in motion.tracks.iter_mut().zip(goals).zip(PERIODS) {
                track.advance(dt, period, goal);
            }
            let cadence = if state == Bridge::Progress { 0.62 } else { 0.095 };
            motion.dial =
                (motion.dial + dt * cadence * (1. - 2. * motion.turn.position)).rem_euclid(1.);
        } else {
            motion.turn = SpringState { position: turn, velocity: 0. };
            motion.split = SpringState { position: split, velocity: 0. };
            motion.hover = SpringState { position: hover, velocity: 0. };
            motion.tracks = goals;
            if !motion.running {
                motion.elapsed = 1.;
            }
        }
        motion.last = motion.running.then_some(now);
    }
}

pub(super) fn ease(value: f32) -> f32 {
    let t = value.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reversal_is_continuous_and_independent_of_frame_rate() {
        let start = Track { position: 0.3, weight: 0.4, speed: 1. };
        let goal = Track { speed: -1., weight: 1., ..start };
        let mut slow = start;
        let mut fast = start;
        for i in 0..120 {
            fast.advance(1. / 120., 10., goal);
            if i == 0 {
                assert!(fast.position > start.position && fast.speed > 0.8);
            }
            if i % 4 == 3 {
                slow.advance(1. / 30., 10., goal);
                assert!((slow.position - fast.position).abs() < 0.00001);
            }
        }
        assert!(fast.speed < -0.99 && fast.position < start.position);
        assert!(fast.weight > 0.99);
    }

    #[test]
    fn dial_settles_even_when_interrupted() {
        let mut spring = SpringState::default();
        for goal in [1., 0., 1., 0., 1.] {
            for _ in 0..7 {
                let before = spring.position;
                spring = TURN.step(spring, goal, 1. / 60.);
                assert!((before - spring.position).abs() < 0.17);
            }
        }
        for _ in 0..40 {
            spring = TURN.step(spring, 1., 1. / 60.);
        }
        assert!((spring.position - 1.).abs() < 0.001);
    }
}
