//! `motion.toml` schema, spring damping validation, and bounded parser fuzz entry.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Current `motion.toml` schema version.
pub const MOTION_SCHEMA_VERSION: u32 = 1;
/// Maximum transition duration in milliseconds (`prompt.md` §4).
pub const MAX_TRANSITION_MS: u16 = 400;
/// Maximum reduced-motion cross-fade duration in milliseconds.
pub const MAX_CROSS_FADE_MS: u16 = 150;
/// Hard input size cap for motion parsing and fuzzing (`256 KiB`).
pub const MAX_MOTION_BYTES: usize = 256 * 1024;

/// Behavior when OS "reduce animations" is active (`prompt.md` §4, §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReduceMotionMode {
    /// Complete state changes immediately (`0 ms`).
    #[default]
    Instant,
    /// Use short non-spatial cross-fade (`<= 150 ms`).
    CrossFade,
}

/// Durations in milliseconds for non-spring transitions (`<= 400 ms`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransitionDurations {
    /// Hover highlight duration.
    pub hover_ms: u16,
    /// Tab switch transition duration.
    pub tab_switch_ms: u16,
    /// Cursor-away fade duration.
    pub fade_ms: u16,
    /// Reduced-motion cross-fade duration.
    pub cross_fade_ms: u16,
}

impl Default for TransitionDurations {
    fn default() -> Self {
        Self {
            hover_ms: 140,
            tab_switch_ms: 180,
            fade_ms: 200,
            cross_fade_ms: 150,
        }
    }
}

/// Critically/slightly underdamped spring specification (`stiffness`, `damping`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpringSpec {
    /// Spring stiffness (`10.0..=2000.0`).
    pub stiffness: f32,
    /// Viscous damping (`1.0..=200.0`, with `zeta >= 0.4`).
    pub damping: f32,
}

impl SpringSpec {
    /// Computes dimensionless damping ratio `zeta = damping / (2 * sqrt(stiffness))`.
    #[must_use]
    pub fn damping_ratio(self) -> f32 {
        if !self.stiffness.is_finite() || self.stiffness <= 0.0 || !self.damping.is_finite() {
            return 0.0;
        }
        self.damping / (2.0 * self.stiffness.sqrt())
    }

    /// Validates finite bounds and prevents oscillatory under-damped springs (`zeta >= 0.4`).
    pub fn validate(self, field: &'static str) -> Result<(), CoreError> {
        if !self.stiffness.is_finite()
            || !self.damping.is_finite()
            || !(10.0..=2000.0).contains(&self.stiffness)
            || !(1.0..=200.0).contains(&self.damping)
        {
            return Err(CoreError::Validation {
                field,
                reason: "spring stiffness/damping out of finite bounds".to_owned(),
            });
        }
        if self.damping_ratio() < 0.4 {
            return Err(CoreError::Validation {
                field,
                reason: "spring damping ratio zeta must be >= 0.4".to_owned(),
            });
        }
        Ok(())
    }
}

/// Named spring profiles loaded from `[springs]` in `motion.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpringProfiles {
    /// Box open and close animation.
    pub box_open_close: SpringSpec,
    /// Box roll-up/roll-down animation.
    pub box_rollup: SpringSpec,
    /// Box resize and live icon reflow.
    pub box_resize_reflow: SpringSpec,
    /// Rolled-up box hover peek.
    pub hover_peek: SpringSpec,
    /// Drag-and-drop tile reorder.
    pub drag_reorder: SpringSpec,
    /// Phase 4 Island pill morphing spring.
    pub island_morph: SpringSpec,
}

impl Default for SpringProfiles {
    fn default() -> Self {
        Self {
            box_open_close: SpringSpec {
                stiffness: 340.0,
                damping: 30.0,
            },
            box_rollup: SpringSpec {
                stiffness: 420.0,
                damping: 34.0,
            },
            box_resize_reflow: SpringSpec {
                stiffness: 380.0,
                damping: 32.0,
            },
            hover_peek: SpringSpec {
                stiffness: 460.0,
                damping: 36.0,
            },
            drag_reorder: SpringSpec {
                stiffness: 500.0,
                damping: 38.0,
            },
            island_morph: SpringSpec {
                stiffness: 360.0,
                damping: 30.0,
            },
        }
    }
}

/// Motion duration and spring configuration loaded from `motion.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MotionConfig {
    /// Schema version (`MOTION_SCHEMA_VERSION`).
    pub schema_version: u32,
    /// Respect OS "reduce animations" setting.
    pub respect_reduce_motion: bool,
    /// Reduced-motion fallback behavior.
    pub reduce_motion_mode: ReduceMotionMode,
    /// Default short UI transition duration in milliseconds (`<= 400`).
    pub transition_ms: u16,
    /// Per-action transition durations (`<= 400`).
    pub transitions: TransitionDurations,
    /// Interruptible spring profiles.
    pub springs: SpringProfiles,
}

impl Default for MotionConfig {
    fn default() -> Self {
        Self {
            schema_version: MOTION_SCHEMA_VERSION,
            respect_reduce_motion: true,
            reduce_motion_mode: ReduceMotionMode::Instant,
            transition_ms: 180,
            transitions: TransitionDurations::default(),
            springs: SpringProfiles::default(),
        }
    }
}

impl MotionConfig {
    /// Parses `raw` TOML (stripping UTF-8 BOM) and enforces duration and damping invariants.
    pub fn parse_and_validate(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > MAX_MOTION_BYTES {
            return Err(CoreError::Validation {
                field: "motion",
                reason: "input exceeds 256 KiB limit".to_owned(),
            });
        }
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let parsed: Self = toml::from_str(clean)
            .map_err(|err| CoreError::Serialization(format!("invalid motion.toml: {err}")))?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Serializes this motion configuration to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        self.validate()?;
        toml::to_string_pretty(self)
            .map_err(|err| CoreError::Serialization(format!("failed to serialize motion: {err}")))
    }

    /// Validates schema version, transition caps (`<= 400 ms`), and spring damping ratios (`zeta >= 0.4`).
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != MOTION_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "motion",
                found: self.schema_version,
                expected: MOTION_SCHEMA_VERSION,
            });
        }
        for (field, ms) in [
            ("transition_ms", self.transition_ms),
            ("transitions.hover_ms", self.transitions.hover_ms),
            ("transitions.tab_switch_ms", self.transitions.tab_switch_ms),
            ("transitions.fade_ms", self.transitions.fade_ms),
        ] {
            if ms > MAX_TRANSITION_MS {
                return Err(CoreError::Validation {
                    field,
                    reason: format!("{ms} ms exceeds 400 ms ceiling"),
                });
            }
        }
        if self.transitions.cross_fade_ms > MAX_CROSS_FADE_MS {
            return Err(CoreError::Validation {
                field: "transitions.cross_fade_ms",
                reason: format!(
                    "{} ms exceeds {MAX_CROSS_FADE_MS} ms ceiling",
                    self.transitions.cross_fade_ms
                ),
            });
        }
        self.springs
            .box_open_close
            .validate("springs.box_open_close")?;
        self.springs.box_rollup.validate("springs.box_rollup")?;
        self.springs
            .box_resize_reflow
            .validate("springs.box_resize_reflow")?;
        self.springs.hover_peek.validate("springs.hover_peek")?;
        self.springs.drag_reorder.validate("springs.drag_reorder")?;
        self.springs.island_morph.validate("springs.island_morph")
    }
}

/// Bounded (`<= 256 KiB`), panic-free fuzz entrypoint for `motion.toml` parsing.
pub fn fuzz_parse_motion(raw: &[u8]) {
    if raw.len() > MAX_MOTION_BYTES {
        return;
    }
    if let Ok(text) = std::str::from_utf8(raw)
        && let Ok(motion) = MotionConfig::parse_and_validate(text)
    {
        let _ = motion.to_toml_string();
    }
}

#[cfg(test)]
#[path = "motion_tests.rs"]
mod tests;
