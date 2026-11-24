#![forbid(unsafe_code)]
//! Backend-agnostic scene graph, layout direction, and design token primitives.

pub mod backend;
pub mod geometry;
pub mod scene;
pub mod text;
pub mod tokens;

pub use backend::{
    BitmapPixelFormat, BitmapUpload, BoxSurfaceRenderer, FrameStats, NativeSurfaceHandle,
    NoopRenderer, RendererBackend, SurfaceConfig,
};
pub use deskr_anim as anim;
pub use geometry::{HorizontalAlign, Insets, Point, Rect, Size, mirror_rect};
pub use scene::{BitmapId, DrawOp, FrameScene, SceneNode};
pub use text::{
    FontWeight, TextAlign, TextDirection, TextMeasurer, TextMetrics, TextRequest, TextStyle,
    contains_rtl_script,
};
pub use tokens::{Color, DesignTokens, ElevationLevel, RadiusScale};

use deskr_core::ThemeTokens;
use thiserror::Error;

/// Errors raised during scene layout, token validation, or renderer submission.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum UiError {
    /// Layout dimension or scale factor was invalid.
    #[error("invalid layout metric: {0}")]
    InvalidMetric(&'static str),
    /// Referenced surface ID does not exist or was destroyed.
    #[error("surface {0} not found")]
    SurfaceNotFound(u64),
    /// Referenced bitmap ID does not exist or was destroyed.
    #[error("bitmap {0} not found")]
    BitmapNotFound(u64),
    /// Backend rendering or device operation failed.
    #[error("renderer backend error: {0}")]
    Backend(String),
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
            motion: anim::SpringParams::default(),
        };
        assert!(node.validate().is_ok());
    }
}
