//! Styling palette and geometry helpers for [`super::taskbar_scene`] across all 14 presets.

use deskr_core::TaskbarStylePreset;

use crate::geometry::Rect;
use crate::scene::{DrawOp, FrameScene};
use crate::tokens::{Color, DesignTokens};

/// Resolved visual properties for a rendered Deskr Direct2D Taskbar/Dock surface.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TaskbarVisualStyle {
    pub(crate) fill: Color,
    pub(crate) border: Color,
    pub(crate) highlight_top: Option<Color>,
    pub(crate) text_primary: Color,
    pub(crate) text_muted: Color,
    pub(crate) pill_hover: Color,
    pub(crate) pill_active: Color,
    pub(crate) corner_radius: f32,
    pub(crate) squircle: bool,
    pub(crate) floating_island: bool,
    pub(crate) bubbles: bool,
}

fn preset_base_and_alpha(
    preset: TaskbarStylePreset,
    tint: Option<Color>,
    acc: Color,
) -> (Color, f32) {
    match preset {
        TaskbarStylePreset::TransparentClear => (tint.unwrap_or(Color::rgb(16, 20, 28)), 42.0),
        TaskbarStylePreset::TransparentAccented => (acc, 108.0),
        TaskbarStylePreset::TransparentBlack => (tint.unwrap_or(Color::rgb(10, 12, 16)), 148.0),
        TaskbarStylePreset::TransparentWhite => (tint.unwrap_or(Color::rgb(244, 247, 252)), 162.0),
        TaskbarStylePreset::AcrylicClear => (tint.unwrap_or(Color::rgb(26, 31, 42)), 156.0),
        TaskbarStylePreset::AcrylicAccented => (acc, 184.0),
        TaskbarStylePreset::AcrylicBlack => (tint.unwrap_or(Color::rgb(14, 17, 23)), 214.0),
        TaskbarStylePreset::AcrylicWhite => (tint.unwrap_or(Color::rgb(246, 248, 252)), 218.0),
        TaskbarStylePreset::WindowGlass => (tint.unwrap_or(Color::rgb(28, 46, 68)), 176.0),
        TaskbarStylePreset::Bubbles => (tint.unwrap_or(Color::rgb(20, 24, 34)), 208.0),
        TaskbarStylePreset::DockLike => (tint.unwrap_or(Color::rgb(20, 24, 34)), 206.0),
        TaskbarStylePreset::Matter => (tint.unwrap_or(Color::rgb(26, 30, 39)), 228.0),
        TaskbarStylePreset::Squircle | TaskbarStylePreset::InitialSetting => {
            (tint.unwrap_or(Color::rgb(20, 24, 33)), 212.0)
        }
    }
}

pub(crate) fn resolve_taskbar_style(
    preset: TaskbarStylePreset,
    opacity_pct: u8,
    tint_rgb: Option<u32>,
    tokens: &DesignTokens,
) -> TaskbarVisualStyle {
    let op = f32::from(opacity_pct.min(100)) / 100.0;
    let tint = tint_rgb.map(|rgb| {
        Color::rgb(((rgb >> 16) & 0xFF) as u8, ((rgb >> 8) & 0xFF) as u8, (rgb & 0xFF) as u8)
    });
    let (base, base_a) = preset_base_and_alpha(preset, tint, tint.unwrap_or(tokens.accent));
    let is_light = matches!(
        preset,
        TaskbarStylePreset::TransparentWhite | TaskbarStylePreset::AcrylicWhite
    );
    let fill_a = (base_a * op).round().clamp(18.0, 248.0) as u8;
    let border = if is_light {
        Color::rgba(15, 23, 42, 42)
    } else if preset == TaskbarStylePreset::WindowGlass {
        Color::rgba(200, 232, 255, 118)
    } else {
        Color::rgba(255, 255, 255, 38)
    };
    let highlight_top = match preset {
        TaskbarStylePreset::WindowGlass => Some(Color::rgba(255, 255, 255, 96)),
        TaskbarStylePreset::AcrylicClear
        | TaskbarStylePreset::AcrylicAccented
        | TaskbarStylePreset::AcrylicBlack
        | TaskbarStylePreset::AcrylicWhite => Some(Color::rgba(255, 255, 255, 42)),
        _ => None,
    };
    TaskbarVisualStyle {
        fill: Color::rgba(base.r, base.g, base.b, fill_a),
        border,
        highlight_top,
        text_primary: if is_light { Color::rgb(18, 24, 34) } else { Color::rgb(242, 246, 252) },
        text_muted: if is_light { Color::rgb(71, 85, 105) } else { Color::rgb(176, 186, 204) },
        pill_hover: if is_light { Color::rgba(15, 23, 42, 24) } else { Color::rgba(255, 255, 255, 34) },
        pill_active: if is_light { Color::rgba(15, 23, 42, 42) } else { Color::rgba(255, 255, 255, 52) },
        corner_radius: match preset {
            TaskbarStylePreset::Bubbles => 20.0,
            TaskbarStylePreset::DockLike => 16.0,
            TaskbarStylePreset::Matter => 12.0,
            TaskbarStylePreset::Squircle => 14.0,
            _ => 0.0,
        },
        squircle: preset == TaskbarStylePreset::Squircle,
        floating_island: matches!(
            preset,
            TaskbarStylePreset::DockLike | TaskbarStylePreset::Matter | TaskbarStylePreset::Squircle
        ),
        bubbles: preset == TaskbarStylePreset::Bubbles,
    }
}

pub(crate) fn draw_bar_container(rect: Rect, style: &TaskbarVisualStyle, scene: &mut FrameScene) {
    if style.squircle {
        scene.push(DrawOp::FillSuperEllipse { rect, exponent: 4.5, color: style.fill });
        scene.push(DrawOp::StrokeSuperEllipse { rect, exponent: 4.5, stroke_width: 1.0, color: style.border });
        return;
    }
    scene.push(DrawOp::FillRoundedRect { rect, radius: style.corner_radius, color: style.fill });
    scene.push(DrawOp::StrokeRoundedRect { rect, radius: style.corner_radius, stroke_width: 1.0, color: style.border });
    if let Some(hl) = style.highlight_top {
        scene.push(DrawOp::DrawLine {
            p0: crate::geometry::Point::new(rect.x + style.corner_radius.max(2.0), rect.y + 1.0),
            p1: crate::geometry::Point::new(rect.right() - style.corner_radius.max(2.0), rect.y + 1.0),
            stroke_width: 1.0,
            color: hl,
        });
    }
}

pub(crate) fn draw_button_plate(
    rect: Rect,
    active: bool,
    hovered: bool,
    style: &TaskbarVisualStyle,
    scene: &mut FrameScene,
) {
    let color = if active { style.pill_active } else if hovered { style.pill_hover } else { return; };
    if style.squircle {
        scene.push(DrawOp::FillSuperEllipse { rect, exponent: 4.5, color });
    } else {
        scene.push(DrawOp::FillRoundedRect { rect, radius: if style.bubbles { 14.0 } else { 8.0 }, color });
    }
}
