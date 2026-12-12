//! Non-destructive Direct2D super-ellipse icon frame styling (`InitialSetting`, Apple, Samsung, Circular).

use deskr_core::{DesktopIconStyleConfig, DesktopIconStylePreset};

use crate::geometry::Rect;
use crate::scene::{DrawOp, FrameScene};
use crate::tokens::{Color, DesignTokens};

/// Draws a non-destructive super-ellipse backing plate behind `icon_rect` when styled, and returns
/// the inner destination rectangle for the OS shell icon bitmap.
#[must_use]
pub fn draw_styled_icon_frame(
    icon_rect: Rect,
    style: &DesktopIconStyleConfig,
    opacity: f32,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) -> Rect {
    if style.preset == DesktopIconStylePreset::InitialSetting {
        return icon_rect;
    }
    let exponent = style.superellipse_exponent();
    let alpha_pct = f32::from(style.backing_opacity_pct.min(100)) / 100.0;
    let fill_a = (255.0 * alpha_pct * opacity.clamp(0.0, 1.0))
        .round()
        .clamp(0.0, 255.0) as u8;
    if fill_a > 0 {
        let fallback_rgb = if tokens.surface_bg.r < 128 {
            0x1E2330
        } else {
            0xF8FAFC
        };
        let base_rgb = style.backing_tint_rgb.unwrap_or(fallback_rgb);
        let fill = Color::rgba(
            ((base_rgb >> 16) & 0xFF) as u8,
            ((base_rgb >> 8) & 0xFF) as u8,
            (base_rgb & 0xFF) as u8,
            fill_a,
        );
        scene.push(DrawOp::FillSuperEllipse {
            rect: icon_rect,
            exponent,
            color: fill,
        });
    }
    if style.subtle_border {
        let rim_a = (96.0 * opacity.clamp(0.0, 1.0)).round().clamp(0.0, 255.0) as u8;
        let rim = if tokens.surface_bg.r < 128 {
            Color::rgba(255, 255, 255, rim_a)
        } else {
            Color::rgba(15, 23, 42, rim_a / 2)
        };
        scene.push(DrawOp::StrokeSuperEllipse {
            rect: icon_rect,
            exponent,
            stroke_width: 1.0,
            color: rim,
        });
    }
    let scale = (f32::from(style.inner_icon_scale_pct.clamp(50, 100)) / 100.0).clamp(0.5, 1.0);
    let inner_w = icon_rect.width * scale;
    let inner_h = icon_rect.height * scale;
    Rect::new(
        icon_rect.x + (icon_rect.width - inner_w) * 0.5,
        icon_rect.y + (icon_rect.height - inner_h) * 0.5,
        inner_w,
        inner_h,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styled_icon_frame_noop_on_initial_and_draws_superellipse_for_presets() {
        let tokens = DesignTokens::dark(Color::rgb(0x38, 0xBD, 0xF8), false);
        let r = Rect::new(10.0, 10.0, 48.0, 48.0);
        let mut scene = FrameScene::default();
        let initial = DesktopIconStyleConfig::default();
        assert_eq!(
            draw_styled_icon_frame(r, &initial, 1.0, &tokens, &mut scene),
            r
        );
        assert!(scene.ops.is_empty());

        for preset in [
            DesktopIconStylePreset::AppleStyle,
            DesktopIconStylePreset::SamsungStyle,
            DesktopIconStylePreset::CircularStyle,
        ] {
            scene.ops.clear();
            let cfg = DesktopIconStyleConfig::defaults_for_preset(preset);
            let inner = draw_styled_icon_frame(r, &cfg, 1.0, &tokens, &mut scene);
            assert!(inner.width < r.width && inner.x > r.x);
            assert!(
                scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, DrawOp::FillSuperEllipse { .. }))
            );
            assert!(
                scene
                    .ops
                    .iter()
                    .any(|op| matches!(op, DrawOp::StrokeSuperEllipse { .. }))
            );
        }
    }
}
