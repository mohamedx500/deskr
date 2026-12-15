//! Tile, label, and hover tooltip draw helpers for [`crate::unboxed_scene`].

use deskr_core::DesktopIconStyleConfig;

use crate::LayoutDirection;
use crate::geometry::Rect;
use crate::icon_style::draw_styled_icon_frame;
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};
use crate::unboxed_scene::{UnboxedOverlayMetrics, UnboxedTileView};

pub(crate) fn draw_unboxed_tile(
    tile: &UnboxedTileView<'_>,
    icon_style: &DesktopIconStyleConfig,
    metrics: &UnboxedOverlayMetrics,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let r = tile.rect_dip;
    if r.width < 12.0 || r.height < 12.0 {
        return;
    }
    let opacity = if tile.is_drag_source { 0.35 } else { 1.0 };
    draw_unboxed_tile_chrome(tile, r, tokens, scene);
    let icon_sz = metrics
        .icon_size_dip
        .clamp(16.0, 256.0)
        .min((r.width - 4.0).max(16.0));
    let icon_rect = Rect::new(
        r.x + (r.width - icon_sz) * 0.5,
        r.y + metrics.icon_top_pad_dip.max(0.0),
        icon_sz,
        icon_sz,
    );
    let inner_rect = draw_styled_icon_frame(icon_rect, icon_style, opacity, tokens, scene);
    if let Some(bmp) = tile.icon {
        scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: inner_rect,
            opacity,
        });
    } else {
        let a_fill = if tile.is_drag_source { 12 } else { 28 };
        let a_stroke = if tile.is_drag_source { 24 } else { 64 };
        scene.push(DrawOp::FillRoundedRect {
            rect: inner_rect,
            radius: tokens.radii.sm,
            color: Color::rgba(255, 255, 255, a_fill),
        });
        scene.push(DrawOp::StrokeRoundedRect {
            rect: inner_rect,
            radius: tokens.radii.sm,
            stroke_width: 1.0,
            color: Color::rgba(255, 255, 255, a_stroke),
        });
    }
    draw_unboxed_label(
        tile.label,
        r,
        icon_rect,
        tile.is_selected,
        opacity,
        metrics,
        tokens,
        dir,
        locale,
        scene,
    );
}

fn draw_unboxed_tile_chrome(
    tile: &UnboxedTileView<'_>,
    r: Rect,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) {
    if tile.is_selected {
        let fill = if tokens.high_contrast {
            tokens.selected_bg
        } else {
            Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 72)
        };
        scene.push(DrawOp::FillRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            color: fill,
        });
        scene.push(DrawOp::StrokeRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            stroke_width: 1.25,
            color: tokens.accent,
        });
    } else if tile.is_hovered {
        let hover_fill = if tokens.high_contrast {
            tokens.hover_bg
        } else {
            Color::rgba(255, 255, 255, 36)
        };
        scene.push(DrawOp::FillRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            color: hover_fill,
        });
        scene.push(DrawOp::StrokeRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            stroke_width: 1.0,
            color: Color::rgba(255, 255, 255, 76),
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_unboxed_label(
    label: &str,
    tile_rect: Rect,
    icon_rect: Rect,
    allow_expanded: bool,
    opacity: f32,
    metrics: &UnboxedOverlayMetrics,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let font_size = if metrics.label_font_size_dip > 0.0 {
        metrics.label_font_size_dip
    } else {
        12.0
    } * tokens.text_scale;
    let (shaped, single_line, bounds) = compute_unboxed_label_layout(
        label,
        tile_rect,
        icon_rect,
        allow_expanded,
        font_size,
        metrics,
    );
    let alpha = |a: u8| ((f32::from(a) * opacity).round().clamp(0.0, 255.0)) as u8;
    let mut emit = |rect: Rect, color: Color| {
        push_label_text(
            &shaped,
            rect,
            font_size,
            color,
            single_line,
            metrics,
            tokens,
            dir,
            locale,
            scene,
        );
    };
    if !tokens.high_contrast {
        for (dx, dy, a) in [(0.0, 1.0, 225u8), (1.0, 1.0, 150u8)] {
            emit(
                Rect::new(bounds.x + dx, bounds.y + dy, bounds.width, bounds.height),
                Color::rgba(0, 0, 0, alpha(a)),
            );
        }
    }
    let fg = if tokens.high_contrast {
        tokens.text_primary
    } else {
        Color::rgba(255, 255, 255, alpha(250))
    };
    emit(bounds, fg);
}

fn compute_unboxed_label_layout<'a>(
    label: &'a str,
    tile_rect: Rect,
    icon_rect: Rect,
    allow_expanded: bool,
    font_size: f32,
    metrics: &UnboxedOverlayMetrics,
) -> (std::borrow::Cow<'a, str>, bool, Rect) {
    let line_h = (font_size * 1.32).ceil();
    let label_top = icon_rect.bottom() + metrics.label_gap_dip.max(0.0);
    let available_h = (tile_rect.bottom() - label_top - 2.0).max(line_h);
    let single_line = !allow_expanded && !label.chars().any(char::is_whitespace);
    let shaped = if !allow_expanded && !single_line && label.contains('-') {
        std::borrow::Cow::Owned(label.replace('-', "-\u{2060}"))
    } else {
        std::borrow::Cow::Borrowed(label)
    };
    let label_h = if allow_expanded {
        available_h.max(line_h * 3.0)
    } else if single_line {
        line_h
    } else {
        available_h.min(line_h * 2.0)
    };
    let bounds = Rect::new(tile_rect.x, label_top, tile_rect.width.max(16.0), label_h);
    (shaped, single_line, bounds)
}

#[allow(clippy::too_many_arguments)]
fn push_label_text(
    label: &str,
    bounds: Rect,
    font_size: f32,
    color: Color,
    single_line: bool,
    metrics: &UnboxedOverlayMetrics,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let family = if metrics.label_font_family.trim().is_empty() {
        tokens.font_family.clone()
    } else {
        metrics.label_font_family.clone()
    };
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: label.to_owned(),
            bounds,
            style: TextStyle {
                font_family: family,
                font_size,
                weight: metrics.label_font_weight,
                color,
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line,
        },
    });
}

pub(crate) fn draw_hover_tooltip(
    tile: &UnboxedTileView<'_>,
    surface_w: f32,
    surface_h: f32,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let tip_w = (tile.label.chars().count() as f32 * 6.8 + 18.0).clamp(120.0, 320.0);
    let tip_h = 26.0;
    let x = (tile.rect_dip.x + (tile.rect_dip.width - tip_w) * 0.5)
        .clamp(8.0, (surface_w - tip_w - 8.0).max(8.0));
    let below = tile.rect_dip.bottom() + 4.0;
    let y = if below + tip_h <= surface_h - 4.0 {
        below
    } else {
        (tile.rect_dip.y - tip_h - 4.0).max(4.0)
    };
    let tip = Rect::new(x, y, tip_w, tip_h);
    scene.push(DrawOp::FillRoundedRect {
        rect: tip,
        radius: 6.0,
        color: Color::rgba(15, 18, 24, 236),
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: tip,
        radius: 6.0,
        stroke_width: 1.0,
        color: Color::rgba(255, 255, 255, 36),
    });
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: tile.label.to_owned(),
            bounds: Rect::new(tip.x + 8.0, tip.y + 5.0, tip.width - 16.0, 18.0),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 11.5 * tokens.text_scale,
                weight: FontWeight::Regular,
                color: Color::rgba(245, 247, 250, 250),
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
}
