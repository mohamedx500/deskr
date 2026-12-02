//! Pure backend-agnostic scene builder for the transparent unboxed desktop icon overlay.

use crate::LayoutDirection;
use crate::geometry::Rect;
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
}

/// Builds a fully transparent overlay [`FrameScene`] rendering only unboxed desktop icon tiles.
///
/// Emits zero full-screen background fills so empty regions remain 100% transparent and click-through.
pub fn build_unboxed_overlay_scene(
    width_dip: f32,
    height_dip: f32,
    tiles: &[UnboxedTileView<'_>],
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    scene.clear_preserving_capacity(width_dip.max(1.0), height_dip.max(1.0), dir);
    for tile in tiles {
        draw_unboxed_tile(tile, tokens, dir, locale, scene);
    }
}

fn draw_unboxed_tile(
    tile: &UnboxedTileView<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let r = tile.rect_dip;
    if r.width < 12.0 || r.height < 12.0 {
        return;
    }
    draw_unboxed_tile_chrome(tile, r, tokens, scene);
    let icon_sz = 48.0_f32.min((r.width - 12.0).max(16.0));
    let icon_rect = Rect::new(r.x + (r.width - icon_sz) * 0.5, r.y + 6.0, icon_sz, icon_sz);
    if let Some(bmp) = tile.icon {
        scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: icon_rect,
            opacity: 1.0,
        });
    } else {
        scene.push(DrawOp::FillRoundedRect {
            rect: icon_rect,
            radius: tokens.radii.sm,
            color: Color::rgba(255, 255, 255, 28),
        });
        scene.push(DrawOp::StrokeRoundedRect {
            rect: icon_rect,
            radius: tokens.radii.sm,
            stroke_width: 1.0,
            color: Color::rgba(255, 255, 255, 64),
        });
    }
    draw_unboxed_label(tile.label, r, icon_rect, tokens, dir, locale, scene);
}

fn draw_unboxed_tile_chrome(
    tile: &UnboxedTileView<'_>,
    r: Rect,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) {
    if tile.is_selected {
        scene.push(DrawOp::FillRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            color: tokens.selected_bg,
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
            Color::rgba(255, 255, 255, 34)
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
            color: Color::rgba(255, 255, 255, 72),
        });
    }
}

fn draw_unboxed_label(
    label: &str,
    tile_rect: Rect,
    icon_rect: Rect,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let label_top = icon_rect.bottom() + 4.0;
    let label_h = (tile_rect.bottom() - label_top - 2.0).max(16.0);
    let bounds = Rect::new(
        tile_rect.x + 2.0,
        label_top,
        (tile_rect.width - 4.0).max(12.0),
        label_h,
    );
    let font_size = 11.5 * tokens.text_scale;
    if !tokens.high_contrast {
        scene.push(DrawOp::DrawText {
            request: TextRequest {
                text: label.to_owned(),
                bounds: Rect::new(bounds.x, bounds.y + 1.0, bounds.width, bounds.height),
                style: TextStyle {
                    font_family: tokens.font_family.clone(),
                    font_size,
                    weight: FontWeight::Regular,
                    color: Color::rgba(0, 0, 0, 196),
                    align: TextAlign::Center,
                    direction: TextDirection::from_layout(dir),
                    locale: locale.to_owned(),
                },
                single_line: false,
            },
        });
    }
    let fg = if tokens.high_contrast {
        tokens.text_primary
    } else {
        Color::rgba(255, 255, 255, 248)
    };
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: label.to_owned(),
            bounds,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size,
                weight: FontWeight::Regular,
                color: fg,
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: false,
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_scene_is_transparent_and_renders_icons_and_shadowed_labels() {
        let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), false);
        let tiles = [
            UnboxedTileView {
                rect_dip: Rect::new(12.0, 12.0, 84.0, 92.0),
                label: "Recycle Bin",
                icon: Some(BitmapId(7)),
                is_hovered: false,
                is_selected: true,
            },
            UnboxedTileView {
                rect_dip: Rect::new(12.0, 112.0, 84.0, 92.0),
                label: "Notes.txt",
                icon: None,
                is_hovered: true,
                is_selected: false,
            },
        ];
        let mut scene = FrameScene::default();
        build_unboxed_overlay_scene(
            1920.0,
            1032.0,
            &tiles,
            &tokens,
            LayoutDirection::Ltr,
            "en-US",
            &mut scene,
        );
        assert!(scene.validate().is_ok());
        // No full-screen opaque or translucent backdrop fill.
        assert!(!scene.ops.iter().any(|op| matches!(
            op,
            DrawOp::FillRoundedRect { rect, .. } if rect.width > 500.0 && rect.height > 500.0
        )));
        // Renders bitmap for tile 0 and shadowed + foreground text for both tiles.
        assert!(scene
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::DrawBitmap { bitmap: BitmapId(7), .. })));
        let text_ops = scene
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::DrawText { .. }))
            .count();
        assert_eq!(text_ops, 4);
    }
}
