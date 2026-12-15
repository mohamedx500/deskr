//! Pure backend-agnostic scene builder for the transparent unboxed desktop icon overlay.

use deskr_core::DesktopIconStyleConfig;

use crate::LayoutDirection;
use crate::geometry::Rect;
use crate::scene::{BitmapId, DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};
use crate::unboxed_scene_draw::{draw_hover_tooltip, draw_unboxed_label, draw_unboxed_tile};

/// Opaque wallpaper-backed cover drawn behind unboxed tiles during `SHELLDLL_DefView` transitions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnboxedOpaqueCover {
    /// Solid desktop background fallback color (fully opaque).
    pub bg_color: Color,
    /// Optional 1:1 unblurred work-area wallpaper bitmap covering the full overlay rect.
    pub wallpaper: Option<BitmapId>,
}

/// Live native desktop icon metrics in DIPs for 1:1 visual parity with Windows Explorer.
#[derive(Debug, Clone, PartialEq)]
pub struct UnboxedOverlayMetrics {
    /// Native icon glyph edge in DIPs (e.g., `32.0`, `48.0`, `96.0` from `IFolderView2`).
    pub icon_size_dip: f32,
    /// Vertical offset from tile top to icon glyph top in DIPs (`6.0` for standard Explorer grid).
    pub icon_top_pad_dip: f32,
    /// Vertical gap between icon bottom and label top in DIPs (`4.0`).
    pub label_gap_dip: f32,
    /// Native desktop icon title font family from `SPI_GETICONTITLELOGFONT` (empty uses token default).
    pub label_font_family: String,
    /// Native desktop icon title font size in DIPs from `SPI_GETICONTITLELOGFONT` (`12.0`).
    pub label_font_size_dip: f32,
    /// Native desktop icon title font weight from `SPI_GETICONTITLELOGFONT`.
    pub label_font_weight: FontWeight,
    /// Optional opaque wallpaper-backed cover active only during `SW_HIDE`/`SW_SHOW` handoffs.
    pub opaque_cover: Option<UnboxedOpaqueCover>,
}

impl Default for UnboxedOverlayMetrics {
    fn default() -> Self {
        Self {
            icon_size_dip: 48.0,
            icon_top_pad_dip: 6.0,
            label_gap_dip: 4.0,
            label_font_family: String::new(),
            label_font_size_dip: 12.0,
            label_font_weight: FontWeight::Regular,
            opaque_cover: None,
        }
    }
}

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
    let default_metrics = UnboxedOverlayMetrics::default();
    build_unboxed_overlay_scene_with_metrics(
        width_dip,
        height_dip,
        tiles,
        drag_ghost,
        marquee_rect_dip,
        icon_style,
        &default_metrics,
        tokens,
        dir,
        locale,
        scene,
    );
}

/// Builds the transparent overlay scene matching live native Explorer icon size, padding, and font.
#[allow(clippy::too_many_arguments)]
pub fn build_unboxed_overlay_scene_with_metrics(
    width_dip: f32,
    height_dip: f32,
    tiles: &[UnboxedTileView<'_>],
    drag_ghost: Option<&UnboxedDragGhost<'_>>,
    marquee_rect_dip: Option<Rect>,
    icon_style: &DesktopIconStyleConfig,
    metrics: &UnboxedOverlayMetrics,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    scene.clear_preserving_capacity(width_dip.max(1.0), height_dip.max(1.0), dir);
    if let Some(cover) = metrics.opaque_cover {
        let full = Rect::new(0.0, 0.0, width_dip.max(1.0), height_dip.max(1.0));
        scene.push(DrawOp::FillRoundedRect {
            rect: full,
            radius: 0.0,
            color: cover.bg_color,
        });
        if let Some(bitmap) = cover.wallpaper {
            scene.push(DrawOp::DrawBitmap {
                bitmap,
                dest: full,
                opacity: 1.0,
            });
        }
    }
    if let Some(ghost) = drag_ghost {
        for &cell in ghost.target_cells_dip {
            draw_drop_target_cell(cell, tokens, scene);
        }
    }
    for tile in tiles {
        draw_unboxed_tile(tile, icon_style, metrics, tokens, dir, locale, scene);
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
        draw_drag_ghost(ghost, metrics, tokens, dir, locale, scene);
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
    scene.push(DrawOp::FillRoundedRect {
        rect,
        radius: 0.0,
        color: fill,
    });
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
    metrics: &UnboxedOverlayMetrics,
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
    if let Some(bmp) = ghost.icon {
        scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: icon_rect,
            opacity: 0.82,
        });
    }
    draw_unboxed_label(
        ghost.label,
        r,
        icon_rect,
        false,
        0.88,
        metrics,
        tokens,
        dir,
        locale,
        scene,
    );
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
    let badge = Rect::new(
        ghost_rect.right() - badge_w + 4.0,
        ghost_rect.y - 4.0,
        badge_w,
        badge_h,
    );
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

#[cfg(test)]
#[path = "unboxed_scene_tests.rs"]
mod tests;
