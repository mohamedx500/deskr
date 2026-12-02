#![forbid(unsafe_code)]
//! Backend-agnostic scene graph, layout direction, and design token primitives.

pub mod backend;
pub mod box_hit;
pub mod box_scene;
mod box_scene_backdrop;
mod box_scene_chrome;
mod box_scene_items;
pub mod geometry;
pub mod icon_style;
pub mod scene;
mod start_menu_layouts;
pub mod start_menu_scene;
pub mod taskbar_scene;
mod taskbar_scene_styles;
pub mod text;
pub mod tokens;
pub mod tokens_contrast;
pub mod tokens_resolve;
pub mod unboxed_scene;
pub mod widget_scene;
mod widget_scene_cards;
mod widget_scene_clock;
#[cfg(test)]
mod widget_scene_tests;

pub use backend::{
    BitmapPixelFormat, BitmapUpload, BoxSurfaceRenderer, FrameStats, NativeSurfaceHandle,
    NoopRenderer, RendererBackend, SurfaceConfig,
};
pub use box_hit::{BoxHitMap, BoxHitTarget, ResizeEdgeKind};
pub use box_scene::{
    BOX_FILTER_HEIGHT_DIP, BOX_HEADER_HEIGHT_DIP, BOX_TAB_STRIP_HEIGHT_DIP, BoxBackdropView,
    BoxItemView, BoxSceneInput, BoxTabPillView, box_chrome_height, box_chrome_height_for_header,
    box_content_rect, box_content_rect_for_header, build_box_scene, build_box_scene_styled,
};
pub use box_scene_backdrop::effective_header_height;
pub use deskr_anim as anim;
pub use geometry::{HorizontalAlign, Insets, Point, Rect, Size, mirror_rect};
pub use icon_style::draw_styled_icon_frame;
pub use scene::{BitmapId, DrawOp, FrameScene, SceneNode};
pub use start_menu_scene::{
    StartAppView, StartFolderKind, StartMenuHitRegion, StartMenuHitTarget, StartMenuSceneInput,
    StartPowerKind, build_start_menu_scene, start_menu_dimensions_dip,
};
pub use taskbar_scene::{
    TASKBAR_HEIGHT_DIP, TaskbarAppView, TaskbarHitRegion, TaskbarHitTarget, TaskbarSceneInput,
    TaskbarStatusView, build_taskbar_scene,
};
pub use text::{
    FontWeight, TextAlign, TextDirection, TextMeasurer, TextMetrics, TextRequest, TextStyle,
    contains_rtl_script,
};
pub use tokens::{Color, DesignTokens, ElevationLevel, RadiusScale};
pub use tokens_contrast::{blend_over, rendered_contrast, resolve_contrast_safe_tokens};
pub use tokens_resolve::{OsVisualSnapshot, contrast_ratio, select_system_font};
pub use unboxed_scene::{
    UnboxedDragGhost, UnboxedTileView, build_unboxed_overlay_scene,
    build_unboxed_overlay_scene_styled, build_unboxed_overlay_scene_with_drag,
};
pub use widget_scene::{
    WidgetHitAction, WidgetHitRegion, WidgetLabels, WidgetSceneInput, build_widget_scene,
    render_widget_into_rect,
};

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
