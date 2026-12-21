//! The source is the top key. A change of direction swaps both physical keys,
//! preserving momentum if the user changes their mind while they are moving.
mod mechanism;
mod transitions;

use std::time::Instant;

use crate::Direction;
use gpui::{PowerMode, SpringConfig, SpringState, Window};

use super::{Dashboard, Page, routing::Targets};

pub(super) const TURN: SpringConfig = SpringConfig::new(150., 22., 1.);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Signal {
    #[default]
    Bluetooth,
    Locked,
    Send,
    Both,
    Busy,
    Done,
    Warning,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Motion {
    last: Option<Instant>,
    opened: Option<Instant>,
    lift: f32,
    elapsed: f32,
    clock: f32,
    pub running: bool,
    pub active: bool,
    pub signal: Signal,
    pub reverse: bool,
    swap: SpringState,
    hover: SpringState,
    engage: SpringState,
    pub targets: Targets,
    pressure: [SpringState; 2],
}

impl Motion {
    // The keys slide down their stems when the full panel appears. Use time
    // since opening so changing focus never restarts a partly finished spring.
    fn seat_keys(&mut self, now: Instant, folded: bool, quiet: bool) {
        self.lift = 0.;
        if folded {
            self.opened = None;
            return;
        }
        let t = now.duration_since(*self.opened.get_or_insert(now)).as_secs_f32();
        if !quiet && t < 0.6 {
            self.lift = SpringConfig::new(203., 21., 1.)
                .step(SpringState { position: 1., velocity: 0. }, 0., t)
                .position;
        }
    }

    pub fn tap(&mut self, target: Direction) {
        let key = &mut self.pressure[usize::from(target == Direction::ToLinux)];
        key.velocity = 48. * (1. - key.position.clamp(0., 1.));
    }

    fn set_targets(&mut self, targets: Targets) {
        // A queued device gives its destination key a single mechanical tap.
        // Bound the impulse when several rows are selected in quick succession.
        if self.running {
            if targets.windows > self.targets.windows {
                self.tap(Direction::ToWindows);
            }
            if targets.linux > self.targets.linux {
                self.tap(Direction::ToLinux);
            }
        }
        self.targets = targets;
    }

    fn step(&mut self, dt: f32, hover: bool, engaged: bool) {
        let settle = SpringConfig::new(300., 29., 1.);
        let update = |state, config: SpringConfig, value| {
            let target = f32::from(value);
            if self.running {
                config.step(state, target, dt)
            } else {
                SpringState { position: target, velocity: 0. }
            }
        };
        self.swap = update(self.swap, TURN, self.reverse);
        self.hover = update(self.hover, settle, hover);
        self.engage = update(self.engage, settle, engaged);
        for pressure in &mut self.pressure {
            *pressure = update(*pressure, SpringConfig::new(505., 33., 1.), false);
        }
        self.elapsed += dt;
        self.clock = (self.clock + dt * if self.signal == Signal::Busy { 2.1 } else { 0.62 }).fract();
    }

    /// Round the two ends of the physical travel. The underlying spring
    /// still owns velocity, including when direction changes mid-flight.
    fn travel(&self) -> f32 {
        let x = self.swap.position;
        x + (ease(x) - x) * 0.23
    }

    fn moving(&self) -> bool {
        self.lift.abs() > 0.001
            || self.elapsed < 0.65
            || [self.swap, self.hover, self.engage]
                .iter()
                .chain(&self.pressure)
                .any(|s| s.velocity.abs() > 0.01)
    }
}

impl Dashboard {
    pub(super) fn update_motion(&mut self, window: &Window, power: PowerMode) {
        let targets = self.destinations();
        let Targets { windows, linux } = targets;
        let locked = self.chosen.and_then(|i| self.drives.get(i)).is_some_and(|s| s.locked());
        let (reverse, signal) = match (self.pending, self.page) {
            (Some(_), _) => (self.motion.reverse, Signal::Busy),
            (_, Page::Unlock) | (_, Page::Drives) if locked => (false, Signal::Locked),
            (_, Page::Devices | Page::Review | Page::Undo) => {
                let reverse = match (windows, linux) {
                    (w, 0) if w > 0 => true,
                    (0, l) if l > 0 => false,
                    _ => self.queue.direction == Direction::ToWindows,
                };
                (
                    reverse,
                    if targets.mixed() {
                        Signal::Both
                    } else if targets.total() == 0 && self.extras.export.is_some() {
                        Signal::Bluetooth
                    } else {
                        Signal::Send
                    },
                )
            }
            (_, Page::Complete) => (
                if targets.mixed() { self.motion.reverse } else { windows > 0 },
                if self.outcome.errors.is_empty()
                    && self.receipt.as_ref().is_none_or(|r| r.warning.is_none())
                {
                    Signal::Done
                } else {
                    Signal::Warning
                },
            ),
            (_, Page::Drives) => (false, Signal::Bluetooth),
            _ => (self.motion.reverse, Signal::Bluetooth),
        };
        let engaged = match self.page {
            Page::Drives => self.chosen.is_some(),
            Page::Complete | Page::Review => true,
            _ => self.queued() > 0,
        };
        let motion = &mut self.motion;
        motion.active = !self.reduced && window.is_visible() && window.is_window_active();
        motion.running = motion.active && !self.layout.folded && !self.help;
        motion.set_targets(targets);
        let now = Instant::now();
        motion.seat_keys(now, self.layout.folded, self.reduced || power == PowerMode::LowPower);
        if motion.signal != signal || motion.reverse != reverse {
            motion.elapsed = 0.;
        }
        motion.signal = signal;
        motion.reverse = reverse;
        // A key press after an idle interval should still get its first frame.
        let dt = motion.last.map_or(0., |t| now.duration_since(t).as_secs_f32().min(1. / 24.));
        let hover = motion.running && self.hover_direction && self.page == Page::Devices;
        motion.step(dt, hover, engaged);
        motion.last = motion.running.then_some(now);
        if !motion.running {
            motion.elapsed = 1.;
        } else if !motion.moving()
            && signal != Signal::Busy
            && (power == PowerMode::LowPower
                || !matches!(self.page, Page::Drives | Page::Devices | Page::Review)
                || signal == Signal::Locked)
        {
            motion.running = false;
        }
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
    fn keys_settle_once_per_opening_and_skip_the_motion_when_requested() {
        use std::time::Duration;
        let mut motion = Motion::default();
        let start = Instant::now();
        motion.seat_keys(start, false, false);
        assert_eq!(motion.lift, 1.);
        motion.seat_keys(start + Duration::from_millis(95), false, false);
        assert!((0.1..0.9).contains(&motion.lift));
        let later = start + Duration::from_secs(1);
        motion.seat_keys(later, false, false);
        assert_eq!(motion.lift, 0.);
        motion.seat_keys(later, true, false);
        motion.seat_keys(later, false, true);
        assert_eq!(motion.lift, 0.);
        motion.seat_keys(later, true, false);
        motion.seat_keys(later, false, false);
        assert_eq!(motion.lift, 1.);
    }

    #[test]
    fn queue_changes_press_only_the_growing_key_and_pause_resets_both() {
        let mut motion = Motion { running: true, ..Default::default() };
        for linux in 1..50 {
            motion.set_targets(Targets { windows: 0, linux });
            assert_eq!(motion.pressure[0].velocity, 0.);
            assert!((0.0..=48.).contains(&motion.pressure[1].velocity));
            motion.step(1. / 120., false, true);
        }
        motion.set_targets(Targets { windows: 1, linux: 0 });
        assert!(motion.pressure[0].velocity > 0.);
        motion.running = false;
        motion.step(0., false, true);
        for key in motion.pressure {
            assert_eq!((key.position, key.velocity), (0., 0.));
        }
    }

    #[test]
    fn a_turn_is_smooth_at_each_refresh_rate() {
        for fps in [30, 60, 90, 120, 144] {
            let mut motion = Motion { running: true, reverse: true, ..Default::default() };
            let mut previous = 0.;
            for _ in 0..fps {
                motion.step(1. / fps as f32, false, false);
                let position = motion.travel();
                assert!((0.0..1.006).contains(&position));
                assert!((position - previous).abs() <= 6. / fps as f32);
                previous = position;
            }
            assert!((previous - 1.).abs() < 0.001);
        }
    }

    #[test]
    fn keys_resume_from_current_position_and_settle_after_repeated_changes() {
        let mut motion = Motion { running: true, ..Default::default() };
        for reverse in [true, false, true, false, true] {
            motion.reverse = reverse;
            for _ in 0..9 {
                let before = motion.swap.position;
                motion.step(1. / 60., true, false);
                assert!((before - motion.swap.position).abs() < 0.1);
            }
        }
        for _ in 0..90 {
            motion.step(1. / 60., false, true);
        }
        assert!((motion.swap.position - 1.).abs() < 0.001 && !motion.moving());
        motion.running = false;
        motion.reverse = false;
        motion.step(0., false, false);
        assert_eq!(motion.swap.position, 0.);
        assert_eq!(motion.swap.velocity, 0.);
    }
}
