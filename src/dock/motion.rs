//! The dock's own springs: how far it is revealed and how wide its glass is. They are sampled
//! from crownui's closed-form springs on the same clock as the render thread, so the glass
//! keeps pace with the icons the render thread moves, and frames are asked for only while one
//! of them is moving. A new motion profile takes effect at the next target.
//! Disabling motion ends the current transition on the next frame.

use std::time::Duration;

use crownui::prelude::{Cx, MotionPolicy, Spring};
use motion::{Animation, Curve};

use super::state::Dock;

/// One spring for the glass, the icons and the slide, so they move as one body.
pub fn spring() -> Spring {
    Spring::new(0.34, 0.82)
}

#[derive(Debug, Clone, Copy)]
pub struct SpringValue {
    animation: Animation<f32>,
    aim: Option<f32>,
    pub value: f32,
}

impl SpringValue {
    pub fn new(value: f32) -> Self {
        Self {
            animation: Animation::new(value, value, 0.0, Duration::ZERO, Curve::Spring(spring())),
            aim: None,
            value,
        }
    }

    pub fn target(&self) -> f32 {
        self.aim.unwrap_or_else(|| self.animation.target())
    }

    /// Sends the value toward `target` from the next frame, keeping its velocity. Returns
    /// whether the target moved.
    pub fn aim(&mut self, target: f32) -> bool {
        let moved = self.target() != target;
        if moved {
            self.aim = Some(target);
        }
        moved
    }

    /// Samples the spring at `now`, played as `policy` says; returns whether it is still moving.
    fn step(&mut self, now: Duration, policy: MotionPolicy) -> bool {
        let Some(curve) = policy.resolve(spring()) else {
            *self = Self::new(self.target());
            return false;
        };
        if let Some(target) = self.aim.take() {
            self.animation = self.animation.retarget(now, target, curve);
        }
        let sample = self.animation.sample(now);
        self.value = sample.value;
        !sample.finished
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Motion {
    pub reveal: SpringValue,
    pub width: SpringValue,
    scheduled: bool,
}

impl Motion {
    pub fn new(reveal: f32, width: f32) -> Self {
        Self {
            reveal: SpringValue::new(reveal),
            width: SpringValue::new(width),
            scheduled: false,
        }
    }
}

/// Asks for a frame unless one is already coming.
pub fn animate(cx: &mut Cx, dock: Dock) {
    let schedule = dock
        .motion
        .update(cx, |motion| !std::mem::replace(&mut motion.scheduled, true));
    if schedule {
        cx.request_animation_frame(move |cx, now| frame(cx, dock, now));
    }
}

fn frame(cx: &mut Cx, dock: Dock, now: Duration) {
    let policy = cx.motion_policy().get(cx);
    let (moving, reveal, width) = dock.motion.update(cx, |motion| {
        motion.scheduled = false;
        let revealing = motion.reveal.step(now, policy);
        let resizing = motion.width.step(now, policy);
        (
            revealing || resizing,
            motion.reveal.value,
            motion.width.value,
        )
    });
    dock.reveal.set(cx, reveal);
    dock.width.set(cx, width);
    if moving {
        animate(cx, dock);
    }
}

#[cfg(test)]
mod tests {
    use crowntest::{Role, role};

    use super::*;
    use crate::dock::testing::{UNPIN_FIRST, start};

    const FRAME: Duration = Duration::from_millis(8);

    fn time_to_rest(policy: MotionPolicy) -> Duration {
        let mut value = SpringValue::new(0.0);
        value.aim(1.0);
        let mut now = Duration::ZERO;
        while value.step(now, policy) {
            now += FRAME;
        }
        assert_eq!(value.value, 1.0);
        now
    }

    #[test]
    fn the_policy_decides_how_long_the_dock_takes() {
        assert!(time_to_rest(MotionPolicy::Snappy) < time_to_rest(MotionPolicy::Standard));
        assert!(time_to_rest(MotionPolicy::Standard) < time_to_rest(MotionPolicy::Smooth));
        assert_eq!(time_to_rest(MotionPolicy::None), Duration::ZERO);
    }

    #[test]
    fn turning_motion_off_and_on_lands_the_dock_and_then_moves_it_again() {
        let mut value = SpringValue::new(0.0);
        value.aim(1.0);
        value.step(Duration::ZERO, MotionPolicy::Standard);
        assert!(value.step(FRAME, MotionPolicy::Standard));
        assert!(!value.step(2 * FRAME, MotionPolicy::None));
        assert_eq!((value.value, value.target()), (1.0, 1.0));

        value.aim(0.0);
        assert!(value.step(3 * FRAME, MotionPolicy::Smooth));
        assert_eq!(value.value, 1.0, "the dock jumped as motion came back");
    }

    #[test]
    fn a_dock_that_is_fitting_its_icons_stops_asking_for_frames_without_motion() {
        let mut app = start(&["org.example.A", "org.example.B", "org.example.C"]);
        app.click(role(Role::Button).name(UNPIN_FIRST));
        app.advance_ms(33);
        assert!(app.ui().wants_animation_frame());

        app.set_motion_policy(MotionPolicy::None);
        app.advance_ms(16);
        assert!(!app.ui().wants_animation_frame());

        app.click(role(Role::Button).name(UNPIN_FIRST));
        app.advance_ms(16);
        assert!(!app.ui().wants_animation_frame());
    }
}
