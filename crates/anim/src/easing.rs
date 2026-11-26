//! Timed easing curves and interruptible scalar tweens capped at 400 ms (`prompt.md` §6).

/// Maximum allowed non-spring transition duration in seconds (`400 ms`).
pub const MAX_TWEEN_DURATION_SECS: f32 = 0.400;

/// Easing curves for short UI transitions (hover, tab switch, fade).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    /// Constant velocity interpolation.
    Linear,
    /// Decelerating quadratic curve.
    EaseOutQuad,
    /// Decelerating cubic curve.
    #[default]
    EaseOutCubic,
    /// Symmetric ease-in-out cubic curve.
    EaseInOutCubic,
}

impl Easing {
    /// Evaluates the curve at normalized progress `t` clamped to `[0.0, 1.0]`.
    #[must_use]
    pub fn eval(self, t: f32) -> f32 {
        let u = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        match self {
            Self::Linear => u,
            Self::EaseOutQuad => 1.0 - (1.0 - u) * (1.0 - u),
            Self::EaseOutCubic => {
                let inv = 1.0 - u;
                1.0 - inv * inv * inv
            }
            Self::EaseInOutCubic => {
                if u < 0.5 {
                    4.0 * u * u * u
                } else {
                    let f = -2.0 * u + 2.0;
                    1.0 - (f * f * f) * 0.5
                }
            }
        }
    }
}

/// Interruptible scalar tween bounded by `MAX_TWEEN_DURATION_SECS`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TweenState {
    /// Starting scalar value of the active segment.
    pub from: f32,
    /// Target scalar value.
    pub to: f32,
    /// Elapsed time in seconds within the current segment.
    pub elapsed_secs: f32,
    /// Segment duration in seconds (`0.0..=MAX_TWEEN_DURATION_SECS`).
    pub duration_secs: f32,
    /// Active easing curve.
    pub easing: Easing,
    /// Whether the tween is currently animating.
    pub active: bool,
}

impl TweenState {
    /// Creates an idle settled tween at `initial`.
    #[must_use]
    pub const fn settled(initial: f32) -> Self {
        Self {
            from: initial,
            to: initial,
            elapsed_secs: 0.0,
            duration_secs: 0.0,
            easing: Easing::EaseOutCubic,
            active: false,
        }
    }

    /// Returns the current interpolated scalar value.
    #[must_use]
    pub fn value(self) -> f32 {
        if !self.active || self.duration_secs <= 0.0 {
            return self.to;
        }
        let progress = (self.elapsed_secs / self.duration_secs).clamp(0.0, 1.0);
        let k = self.easing.eval(progress);
        self.from + (self.to - self.from) * k
    }

    /// Returns `true` when the tween has completed and requires no further ticks.
    #[must_use]
    pub const fn is_settled(self) -> bool {
        !self.active
    }

    /// Starts or retargets the tween from its current interpolated value toward `target`.
    pub fn start_or_retarget(&mut self, target: f32, duration_secs: f32, easing: Easing) {
        if !target.is_finite() {
            return;
        }
        let current = self.value();
        let capped = if duration_secs.is_finite() {
            duration_secs.clamp(0.0, MAX_TWEEN_DURATION_SECS)
        } else {
            0.0
        };
        if (target - current).abs() <= 1e-4 || capped <= 0.0 {
            self.from = target;
            self.to = target;
            self.elapsed_secs = 0.0;
            self.duration_secs = 0.0;
            self.easing = easing;
            self.active = false;
            return;
        }
        self.from = current;
        self.to = target;
        self.elapsed_secs = 0.0;
        self.duration_secs = capped;
        self.easing = easing;
        self.active = true;
    }

    /// Snaps immediately to `to` and marks settled.
    pub fn snap(&mut self) {
        self.from = self.to;
        self.elapsed_secs = self.duration_secs;
        self.active = false;
    }

    /// Advances elapsed time by `dt_secs`, returning `true` while still animating.
    pub fn step(&mut self, dt_secs: f32) -> bool {
        if !self.active {
            return false;
        }
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return self.active;
        }
        self.elapsed_secs = (self.elapsed_secs + dt_secs).min(self.duration_secs);
        if self.elapsed_secs >= self.duration_secs {
            self.snap();
            return false;
        }
        true
    }
}
