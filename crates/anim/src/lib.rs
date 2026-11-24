#![forbid(unsafe_code)]
//! Deterministic, allocation-free animation primitives for `deskr`.

/// Spring stiffness and damping parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    /// Spring stiffness coefficient.
    pub stiffness: f32,
    /// Damping coefficient.
    pub damping: f32,
}

impl Default for SpringParams {
    fn default() -> Self {
        Self {
            stiffness: 260.0,
            damping: 26.0,
        }
    }
}

/// Scalar spring state supporting interruptible retargeting.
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

    /// Returns `true` when the spring is settled within epsilon and needs no further ticks.
    #[must_use]
    pub fn is_settled(self, epsilon: f32) -> bool {
        (self.target - self.value).abs() <= epsilon && self.velocity.abs() <= epsilon
    }

    /// Advances the spring by `dt_secs` using semi-implicit Euler integration.
    pub fn step(&mut self, params: SpringParams, dt_secs: f32) {
        if dt_secs <= 0.0 {
            return;
        }
        let displacement = self.value - self.target;
        let accel = -params.stiffness * displacement - params.damping * self.velocity;
        self.velocity += accel * dt_secs;
        self.value += self.velocity * dt_secs;
        if self.is_settled(1e-3) {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target_and_settles() {
        let params = SpringParams::default();
        let mut spring = SpringState::settled(0.0);
        spring.target = 100.0;
        for _ in 0..240 {
            spring.step(params, 1.0 / 120.0);
        }
        assert!(spring.is_settled(1e-3));
        assert!((spring.value - 100.0).abs() <= 1e-3);
    }
}
