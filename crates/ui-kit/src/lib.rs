#![forbid(unsafe_code)]
//! Backend-agnostic scene graph, layout direction, and design token primitives.

use deskr_anim::SpringParams;
use deskr_core::ThemeTokens;
use thiserror::Error;

/// Errors raised during scene layout or token validation.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum UiError {
    /// Layout dimension or scale factor was invalid.
    #[error("invalid layout metric: {0}")]
    InvalidMetric(&'static str),
}

/// Text and container layout flow direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutDirection {
    /// Left-to-right flow (e.g. English).
    #[default]
    Ltr,
    /// Right-to-left mirrored flow (e.g. Arabic).
    Rtl,
}

impl LayoutDirection {
    /// Resolves layout direction from core theme tokens.
    #[must_use]
    pub const fn from_theme(tokens: &ThemeTokens) -> Self {
        if tokens.rtl { Self::Rtl } else { Self::Ltr }
    }
}

/// Minimal retained surface node passed to a renderer backend.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneNode {
    /// Logical width in DIPs.
    pub width: f32,
    /// Logical height in DIPs.
    pub height: f32,
    /// Active flow direction.
    pub direction: LayoutDirection,
    /// Spring profile associated with surface transitions.
    pub motion: SpringParams,
}

impl SceneNode {
    /// Validates node dimensions before submitting to a renderer backend.
    pub fn validate(&self) -> Result<(), UiError> {
        if self.width < 0.0 || self.height < 0.0 {
            return Err(UiError::InvalidMetric("dimensions must be non-negative"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_direction_mirrors_when_rtl_is_enabled() {
        let rtl_theme = ThemeTokens {
            rtl: true,
            ..ThemeTokens::default()
        };
        assert_eq!(
            LayoutDirection::from_theme(&rtl_theme),
            LayoutDirection::Rtl
        );

        let node = SceneNode {
            width: 320.0,
            height: 240.0,
            direction: LayoutDirection::from_theme(&rtl_theme),
            motion: SpringParams::default(),
        };
        assert!(node.validate().is_ok());
    }
}
