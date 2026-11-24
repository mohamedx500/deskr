//! Direct2D / DirectComposition renderer backend skeleton for `deskr`.
//!
//! Final renderer selection is gated on Spike S2 (M0.3) and documented in
//! `docs/adr/0002-s2-renderer-selection.md`.

use deskr_core::ThemeTokens;
use deskr_platform::PlatformError;
use deskr_ui_kit::SceneNode;
use thiserror::Error;

/// Errors raised during renderer initialization or frame submission.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RenderError {
    /// Scene validation failed before drawing.
    #[error("invalid scene node: {0}")]
    InvalidScene(#[from] deskr_ui_kit::UiError),
    /// Platform graphics surface is unavailable.
    #[error("platform surface error: {0}")]
    Platform(#[from] PlatformError),
}

/// Placeholder renderer backend pending Spike S2 evaluation.
#[derive(Debug, Default)]
pub struct D2dRendererStub;

impl D2dRendererStub {
    /// Validates a scene frame against active theme tokens without allocating.
    pub fn validate_frame(
        &self,
        node: &SceneNode,
        _theme: &ThemeTokens,
    ) -> Result<(), RenderError> {
        node.validate()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_ui_kit::LayoutDirection;

    #[test]
    fn renderer_stub_validates_scene_node() {
        let renderer = D2dRendererStub;
        let node = SceneNode {
            width: 400.0,
            height: 300.0,
            direction: LayoutDirection::Ltr,
            motion: Default::default(),
        };
        assert!(
            renderer
                .validate_frame(&node, &ThemeTokens::default())
                .is_ok()
        );
    }
}
