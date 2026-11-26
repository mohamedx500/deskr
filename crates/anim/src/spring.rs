//! Deterministic, sub-stepped, velocity-preserving scalar spring primitives.

/// Maximum outer `dt` accepted before clamping (`50 ms`) to prevent post-sleep divergence.
pub const MAX_SPRING_FRAME_DT_SECS: f32 = 0.05;
/// Fixed integration sub-step ceiling (`1/120 s`).
pub const SPRING_SUBSTEP_DT_SECS: f32 = 1.0 / 120.0;
/// Default settling threshold for scalar springs.
pub const DEFAULT_SPRING_EPSILON: f32 = 1e-3;

/// Spring stiffness and damping parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    /// Spring stiffness coefficient.
    pub stiffness: f32,
    /// Viscous damping coefficient.
    pub damping: f32,
}

impl SpringParams {
    /// Constructs spring parameters from explicit stiffness and damping.
    #[must_use]
    pub const fn from_stiffness_damping(stiffness: f32, damping: f32) -> Self {
        Self { stiffness, damping }
    }
}

impl Default for SpringParams {
    fn default() -> Self {
        Self {
            stiffness: 260.0,
            damping: 26.0,
        }
    }
}

/// Scalar spring state supporting interruptible, velocity-preserving retargeting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    /// Current scalar value.
    pub value: f32,
    /// Current scalar velocity in units per second.
    pub velocity: f32,
    /// Target scalar value.
    pub target: f32,
}

impl SpringState {
    /// Creates a settled spring at `initial`.
    #[must_use]
    pub const fn settled(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    /// Returns `true` when the spring is settled within `epsilon` and needs no further ticks.
    #[must_use]
    pub fn is_settled(self, epsilon: f32) -> bool {
        (self.target - self.value).abs() <= epsilon && self.velocity.abs() <= epsilon
    }

    /// Retargets the spring while preserving its current `value` and `velocity`.
    pub fn retarget(&mut self, target: f32) {
        if target.is_finite() {
            self.target = target;
        }
    }

    /// Snaps immediately to `target` with zero velocity (used for `ReduceMotionMode::Instant`).
    pub fn snap(&mut self) {
        self.value = self.target;
        self.velocity = 0.0;
    }

    /// Advances the spring by clamped, sub-stepped `dt_secs`, returning `true` while still active.
    pub fn step_clamped(&mut self, params: SpringParams, dt_secs: f32) -> bool {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return !self.is_settled(DEFAULT_SPRING_EPSILON);
        }
        if self.is_settled(DEFAULT_SPRING_EPSILON) {
            self.snap();
            return false;
        }
        let mut remaining = dt_secs.min(MAX_SPRING_FRAME_DT_SECS);
        while remaining > 0.0 {
            let sub_dt = remaining.min(SPRING_SUBSTEP_DT_SECS);
            self.integrate_substep(params, sub_dt);
            remaining -= sub_dt;
            if self.is_settled(DEFAULT_SPRING_EPSILON) {
                self.snap();
                return false;
            }
        }
        true
    }

    /// Advances the spring by `dt_secs` using clamped sub-stepped semi-implicit Euler integration.
    pub fn step(&mut self, params: SpringParams, dt_secs: f32) {
        let _ = self.step_clamped(params, dt_secs);
    }

    fn integrate_substep(&mut self, params: SpringParams, dt_secs: f32) {
        let prev_value = self.value;
        let displacement = self.value - self.target;
        let accel = -params.stiffness * displacement - params.damping * self.velocity;
        self.velocity += accel * dt_secs;
        self.value += self.velocity * dt_secs;
        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.snap();
            return;
        }
        let mag_eps = (self.target.abs() * 1e-5).max(DEFAULT_SPRING_EPSILON);
        if self.value == prev_value
            && (self.target - self.value).abs() <= mag_eps
            && (self.velocity * dt_secs).abs() <= f32::EPSILON * self.value.abs().max(1.0)
        {
            self.snap();
        }
    }
}
