#![forbid(unsafe_code)]
//! Deterministic, allocation-free animation primitives for `deskr`.

pub mod easing;
pub mod spring;

use std::time::Instant;

pub use easing::{Easing, MAX_TWEEN_DURATION_SECS, TweenState};
pub use spring::{
    DEFAULT_SPRING_EPSILON, MAX_SPRING_FRAME_DT_SECS, SPRING_SUBSTEP_DT_SECS, SpringParams,
    SpringState,
};

/// Tracks active frame ticks and returns `0.0` with no retained timer state when idle.
#[derive(Debug, Clone, Default)]
pub struct MotionClock {
    last_tick: Option<Instant>,
    active: bool,
}

/// Alias matching design-doc terminology for [`MotionClock`].
pub type FrameStepState = MotionClock;

impl MotionClock {
    /// Creates an idle clock producing zero frames until an animation activates.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            last_tick: None,
            active: false,
        }
    }

    /// Returns `true` when at least one animation was active on the last step.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Computes frame `dt` in seconds when `any_active` is `true`, or clears state when idle.
    pub fn begin_frame(&mut self, now: Instant, any_active: bool) -> f32 {
        if !any_active {
            self.reset();
            return 0.0;
        }
        self.active = true;
        let dt = match self.last_tick {
            Some(prev) => now
                .saturating_duration_since(prev)
                .as_secs_f32()
                .clamp(1e-4, MAX_SPRING_FRAME_DT_SECS),
            None => 1.0 / 60.0,
        };
        self.last_tick = Some(now);
        dt
    }

    /// Marks the clock idle so future waits stay `INFINITE` (`0` frames/s).
    pub fn reset(&mut self) {
        self.last_tick = None;
        self.active = false;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn spring_converges_to_target_and_settles() {
        let params = SpringParams::default();
        let mut spring = SpringState::settled(0.0);
        spring.retarget(100.0);
        for _ in 0..240 {
            spring.step(params, 1.0 / 120.0);
        }
        assert!(spring.is_settled(1e-3));
        assert!((spring.value - 100.0).abs() <= 1e-3);
    }

    #[test]
    fn motion_clock_emits_zero_dt_and_clears_when_idle() {
        let t0 = Instant::now();
        let mut clock = MotionClock::new();
        assert_eq!(clock.begin_frame(t0, false), 0.0);
        assert!(!clock.is_active());

        let dt1 = clock.begin_frame(t0, true);
        assert!(dt1 > 0.0 && clock.is_active());
        let dt2 = clock.begin_frame(t0 + Duration::from_millis(8), true);
        assert!((dt2 - 0.008).abs() < 1e-3);

        assert_eq!(
            clock.begin_frame(t0 + Duration::from_millis(16), false),
            0.0
        );
        assert!(!clock.is_active());
    }

    #[test]
    fn tween_retargets_smoothly_and_caps_duration() {
        let mut tween = TweenState::settled(0.0);
        tween.start_or_retarget(1.0, 2.0, Easing::EaseOutCubic);
        assert!((tween.duration_secs - MAX_TWEEN_DURATION_SECS).abs() < 1e-6);
        assert!(tween.step(0.200));
        let mid = tween.value();
        assert!(mid > 0.5 && mid < 1.0);
        tween.start_or_retarget(0.2, 0.200, Easing::Linear);
        assert!((tween.value() - mid).abs() < 1e-5);
        assert!(!tween.step(0.200));
        assert!((tween.value() - 0.2).abs() < 1e-5);
    }

    #[test]
    fn spring_clamped_step_settles_at_extreme_small_and_large_dt() {
        let params = SpringParams::from_stiffness_damping(340.0, 30.0);

        let mut small = SpringState::settled(0.0);
        small.retarget(1000.0);
        for _ in 0..2500 {
            small.step_clamped(params, 0.001);
            assert!(small.value.is_finite() && small.velocity.is_finite());
        }
        assert!(small.is_settled(1e-2));

        let mut large = SpringState::settled(0.0);
        large.retarget(-1000.0);
        for _ in 0..400 {
            large.step_clamped(params, 1.0);
            assert!(large.value.is_finite() && large.velocity.is_finite());
        }
        assert!(large.is_settled(1e-2));
    }

    proptest! {
        #[test]
        fn spring_clamped_step_never_diverges_across_large_dt(
            target in -1000.0f32..1000.0f32,
            dt in 0.001f32..1.0f32,
        ) {
            let params = SpringParams::from_stiffness_damping(340.0, 30.0);
            let mut s = SpringState::settled(0.0);
            s.retarget(target);
            let effective_dt = dt.min(MAX_SPRING_FRAME_DT_SECS);
            let steps = ((2.5 / effective_dt).ceil() as usize).clamp(400, 3000);
            for _ in 0..steps {
                s.step_clamped(params, dt);
                prop_assert!(s.value.is_finite());
                prop_assert!(s.velocity.is_finite());
            }
            prop_assert!(s.is_settled(1e-2));
        }

        #[test]
        fn easing_always_bounded_zero_to_one(t in -0.5f32..1.5f32) {
            for easing in [Easing::Linear, Easing::EaseOutQuad, Easing::EaseOutCubic, Easing::EaseInOutCubic] {
                let v = easing.eval(t);
                prop_assert!((0.0..=1.0).contains(&v));
            }
        }
    }
}
