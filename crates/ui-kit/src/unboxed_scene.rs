//! Pure backend-agnostic scene builder for the transparent unboxed desktop icon overlay.

use deskr_core::DesktopIconStyleConfig;

use crate::LayoutDirection;
use crate::geometry::Rect;
use crate::icon_style::draw_styled_icon_frame;
use crate::scene::{BitmapId, DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};

/// Read-only view model for a single unboxed desktop icon tile in overlay-local DIPs.
#[derive(Debug, Clone, Copy)]
pub struct UnboxedTileView<'a> {
    /// Tile bounding rectangle in overlay-local DIPs.
    pub rect_dip: Rect,
    /// User-visible desktop label.
    pub label: &'a str,
    /// Resolved GPU icon bitmap handle, if already extracted.
    pub icon: Option<BitmapId>,
    /// True when the pointer currently hovers this tile.
    pub is_hovered: bool,
    /// True when this tile is selected.
    pub is_selected: bool,
    /// True when this tile is currently part of an active desktop drag.
    pub is_drag_source: bool,
}

/// Translucent floating drag ghost drawn during desktop icon drag or Box-to-Desktop drag-out.
#[derive(Debug, Clone, Copy)]
pub struct UnboxedDragGhost<'a> {
    /// Ghost bounding rectangle centered around the cursor in overlay-local DIPs.
    pub rect_dip: Rect,
    /// Anchor item display label.
    pub label: &'a str,
    /// Optional resolved GPU icon bitmap.
    pub icon: Option<BitmapId>,
    /// Target desktop grid-cell highlight rectangles in overlay-local DIPs.
    pub target_cells_dip: &'a [Rect],
    /// Total count of dragged items (`> 1` draws a compact count badge pill).
    pub item_count: usize,
}

/// Builds a transparent overlay [`FrameScene`] rendering only unboxed desktop icon tiles.
pub fn build_unboxed_overlay_scene(
    width_dip: f32,
    height_dip: f32,
    tiles: &[UnboxedTileView<'_>],
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    build_unboxed_overlay_scene_with_drag(
        width_dip, height_dip, tiles, None, None, tokens, dir, locale, scene,
    );
}

/// Builds the transparent overlay scene including optional target cells, marquee rect & drag ghost.
#[allow(clippy::too_many_arguments)]
pub fn build_unboxed_overlay_scene_with_drag(
    width_dip: f32,
    height_dip: f32,
    tiles: &[UnboxedTileView<'_>],
    drag_ghost: Option<&UnboxedDragGhost<'_>>,
    marquee_rect_dip: Option<Rect>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let default_style = DesktopIconStyleConfig::default();
    build_unboxed_overlay_scene_styled(
        width_dip,
        height_dip,
        tiles,
        drag_ghost,
        marquee_rect_dip,
        &default_style,
        tokens,
        dir,
        locale,
        scene,
    );
}

/// Builds the transparent overlay scene with non-destructive Direct2D super-ellipse icon styling.
#[allow(clippy::too_many_arguments)]
pub fn build_unboxed_overlay_scene_styled(
    width_dip: f32,
    height_dip: f32,
    tiles: &[UnboxedTileView<'_>],
    drag_ghost: Option<&UnboxedDragGhost<'_>>,
    marquee_rect_dip: Option<Rect>,
    icon_style: &DesktopIconStyleConfig,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    scene.clear_preserving_capacity(width_dip.max(1.0), height_dip.max(1.0), dir);
    if let Some(ghost) = drag_ghost {
        for &cell in ghost.target_cells_dip {
            draw_drop_target_cell(cell, tokens, scene);
        }
    }
    for tile in tiles {
        draw_unboxed_tile(tile, icon_style, tokens, dir, locale, scene);
    }
    if drag_ghost.is_none()
        && marquee_rect_dip.is_none()
        && let Some(hovered) = tiles
            .iter()
            .find(|t| t.is_hovered && !t.is_drag_source && t.label.chars().count() > 22)
    {
        draw_hover_tooltip(hovered, width_dip, height_dip, tokens, dir, locale, scene);
    }
    if let Some(marquee) = marquee_rect_dip
        && marquee.width >= 1.0
        && marquee.height >= 1.0
    {
        draw_marquee_rect(marquee, tokens, scene);
    }
    if let Some(ghost) = drag_ghost {
        draw_drag_ghost(ghost, tokens, dir, locale, scene);
    }
}

fn draw_marquee_rect(rect: Rect, tokens: &DesignTokens, scene: &mut FrameScene) {
    let fill = if tokens.high_contrast {
        tokens.selected_bg
    } else {
        Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 46)
    };
    let border = if tokens.high_contrast {
        tokens.accent
    } else {
        Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 215)
    };
    scene.push(DrawOp::FillRoundedRect { rect, radius: 0.0, color: fill });
    scene.push(DrawOp::StrokeRoundedRect {
        rect,
        radius: 0.0,
        stroke_width: 1.0,
        color: border,
    });
}

fn draw_drop_target_cell(cell: Rect, tokens: &DesignTokens, scene: &mut FrameScene) {
    scene.push(DrawOp::FillRoundedRect {
        rect: cell,
        radius: tokens.radii.sm,
        color: Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 48),
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: cell,
        radius: tokens.radii.sm,
        stroke_width: 1.5,
        color: Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 210),
    });
}

fn draw_drag_ghost(
    ghost: &UnboxedDragGhost<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let r = ghost.rect_dip;
    scene.push(DrawOp::FillRoundedRect {
        rect: r,
        radius: tokens.radii.sm,
        color: Color::rgba(20, 24, 32, 152),
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: r,
        radius: tokens.radii.sm,
        stroke_width: 1.25,
        color: Color::rgba(255, 255, 255, 118),
    });
    let icon_sz = 48.0_f32.min((r.width - 12.0).max(16.0));
    let icon_rect = Rect::new(r.x + (r.width - icon_sz) * 0.5, r.y + 6.0, icon_sz, icon_sz);
    if let Some(bmp) = ghost.icon {
        scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: icon_rect,
            opacity: 0.82,
        });
    }
    draw_unboxed_label(ghost.label, r, icon_rect, false, 0.88, tokens, dir, locale, scene);
    if ghost.item_count > 1 {
        draw_drag_count_badge(r, ghost.item_count, tokens, dir, locale, scene);
    }
}

fn draw_drag_count_badge(
    ghost_rect: Rect,
    count: usize,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let text = count.to_string();
    let badge_w = (text.len() as f32 * 7.0 + 12.0).max(22.0);
    let badge_h = 20.0;
    let badge = Rect::new(ghost_rect.right() - badge_w + 4.0, ghost_rect.y - 4.0, badge_w, badge_h);
    scene.push(DrawOp::FillRoundedRect {
        rect: badge,
        radius: 10.0,
        color: tokens.accent,
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: badge,
        radius: 10.0,
        stroke_width: 1.25,
        color: Color::rgba(255, 255, 255, 220),
    });
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text,
            bounds: Rect::new(badge.x, badge.y + 2.0, badge.width, 16.0),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 11.0 * tokens.text_scale,
                weight: FontWeight::SemiBold,
                color: Color::rgb(255, 255, 255),
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
}

fn draw_unboxed_tile(
    tile: &UnboxedTileView<'_>,
    icon_style: &DesktopIconStyleConfig,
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
    let icon_sz = 48.0_f32.min((r.width - 12.0).max(16.0));
    let icon_rect = Rect::new(r.x + (r.width - icon_sz) * 0.5, r.y + 6.0, icon_sz, icon_sz);
    let inner_rect = draw_styled_icon_frame(icon_rect, icon_style, opacity, tokens, scene);
    if let Some(bmp) = tile.icon {
        scene.push(DrawOp::DrawBitmap { bitmap: bmp, dest: inner_rect, opacity });
    } else {
        let a_fill = if tile.is_drag_source { 12 } else { 28 };
        let a_stroke = if tile.is_drag_source { 24 } else { 64 };
        scene.push(DrawOp::FillRoundedRect { rect: inner_rect, radius: tokens.radii.sm, color: Color::rgba(255, 255, 255, a_fill) });
        scene.push(DrawOp::StrokeRoundedRect { rect: inner_rect, radius: tokens.radii.sm, stroke_width: 1.0, color: Color::rgba(255, 255, 255, a_stroke) });
    }
    draw_unboxed_label(tile.label, r, icon_rect, tile.is_selected, opacity, tokens, dir, locale, scene);
}

fn draw_unboxed_tile_chrome(tile: &UnboxedTileView<'_>, r: Rect, tokens: &DesignTokens, scene: &mut FrameScene) {
    if tile.is_selected {
        let fill = if tokens.high_contrast {
            tokens.selected_bg
        } else {
            Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 72)
        };
        scene.push(DrawOp::FillRoundedRect { rect: r, radius: tokens.radii.sm, color: fill });
        scene.push(DrawOp::StrokeRoundedRect { rect: r, radius: tokens.radii.sm, stroke_width: 1.25, color: tokens.accent });
    } else if tile.is_hovered {
        let hover_fill = if tokens.high_contrast { tokens.hover_bg } else { Color::rgba(255, 255, 255, 36) };
        scene.push(DrawOp::FillRoundedRect { rect: r, radius: tokens.radii.sm, color: hover_fill });
        scene.push(DrawOp::StrokeRoundedRect { rect: r, radius: tokens.radii.sm, stroke_width: 1.0, color: Color::rgba(255, 255, 255, 76) });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_unboxed_label(
    label: &str,
    tile_rect: Rect,
    icon_rect: Rect,
    allow_expanded: bool,
    opacity: f32,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let font_size = 11.5 * tokens.text_scale;
    let line_h = (font_size * 1.32).ceil();
    let label_top = icon_rect.bottom() + 4.0;
    let available_h = (tile_rect.bottom() - label_top - 3.0).max(line_h);
    let label_h = if allow_expanded { available_h.max(line_h * 3.0) } else { available_h.min(line_h * 2.0) };
    let bounds = Rect::new(tile_rect.x + 3.0, label_top, (tile_rect.width - 6.0).max(16.0), label_h);
    let alpha = |a: u8| ((f32::from(a) * opacity).round().clamp(0.0, 255.0)) as u8;
    if !tokens.high_contrast {
        for (dx, dy, a) in [(0.0, 1.0, 225u8), (1.0, 1.0, 150u8)] {
            let s = Rect::new(bounds.x + dx, bounds.y + dy, bounds.width, bounds.height);
            push_label_text(label, s, font_size, Color::rgba(0, 0, 0, alpha(a)), tokens, dir, locale, scene);
        }
    }
    let fg = if tokens.high_contrast { tokens.text_primary } else { Color::rgba(255, 255, 255, alpha(250)) };
    push_label_text(label, bounds, font_size, fg, tokens, dir, locale, scene);
}

#[allow(clippy::too_many_arguments)]
fn push_label_text(
    label: &str,
    bounds: Rect,
    font_size: f32,
    color: Color,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: label.to_owned(),
            bounds,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size,
                weight: FontWeight::Regular,
                color,
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: false,
        },
    });
}

fn draw_hover_tooltip(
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
    let x = (tile.rect_dip.x + (tile.rect_dip.width - tip_w) * 0.5).clamp(8.0, (surface_w - tip_w - 8.0).max(8.0));
    let below = tile.rect_dip.bottom() + 4.0;
    let y = if below + tip_h <= surface_h - 4.0 { below } else { (tile.rect_dip.y - tip_h - 4.0).max(4.0) };
    let tip = Rect::new(x, y, tip_w, tip_h);
    scene.push(DrawOp::FillRoundedRect { rect: tip, radius: 6.0, color: Color::rgba(15, 18, 24, 236) });
    scene.push(DrawOp::StrokeRoundedRect { rect: tip, radius: 6.0, stroke_width: 1.0, color: Color::rgba(255, 255, 255, 36) });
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

#[cfg(test)]
#[path = "unboxed_scene_tests.rs"]
mod tests;
