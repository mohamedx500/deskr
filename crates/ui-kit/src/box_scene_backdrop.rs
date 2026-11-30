//! Per-box backdrop palette resolution, contrast-safe text selection, and frosted bitmap ops.

use crate::LayoutDirection;
use crate::box_hit::{BoxHitMap, BoxHitTarget, HitRectEntry};
use crate::box_scene::{BOX_HEADER_HEIGHT_DIP, BoxSceneInput, scale_alpha};
use crate::box_scene_chrome::build_tab_strip;
use crate::geometry::{Point, Rect, mirror_rect};
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};
use crate::tokens_contrast::resolve_contrast_safe_tokens;

/// Computes effective title bar height in DIPs so fonts up to `32.0` DIPs never clip.
#[must_use]
pub fn effective_header_height(title_font_size_dip: f32, text_scale: f32) -> f32 {
    let size = if title_font_size_dip.is_finite() {
        title_font_size_dip.clamp(8.0, 32.0)
    } else {
        13.0
    };
    let scale = if text_scale.is_finite() {
        text_scale.clamp(1.0, 2.25)
    } else {
        1.0
    };
    (size * scale * 1.4 + 12.0).max(BOX_HEADER_HEIGHT_DIP)
}

/// Resolves effective tokens for a single box, applying `box_color_rgb` and WCAG `>= 4.5:1` text contrast.
pub(crate) fn resolve_box_tokens(input: &BoxSceneInput<'_>, base: &DesignTokens) -> DesignTokens {
    let mut out = base.clone();
    if let Some(fam) = input.title_font_family {
        let trimmed = fam.trim();
        if !trimmed.is_empty() {
            out.font_family = trimmed.to_owned();
        }
    }
    if let Some(sz) = input.title_font_size_dip
        && sz.is_finite()
    {
        out.title_font_size_dip = sz.clamp(8.0, 32.0);
    }
    if base.high_contrast {
        return out;
    }
    if let Some(rgb) = input.box_color_rgb {
        apply_custom_box_color(&mut out, base, rgb);
    }
    out
}

fn apply_custom_box_color(out: &mut DesignTokens, base: &DesignTokens, rgb: u32) {
    out.surface_bg = Color::from_rgb_u32(rgb, base.surface_bg.a);
    resolve_contrast_safe_tokens(out);
}

pub(crate) fn push_box_backdrop(
    scene: &mut FrameScene,
    input: &BoxSceneInput<'_>,
    w: f32,
    anim_h: f32,
    tokens: &DesignTokens,
) {
    let bounds = Rect::new(0.0, 0.0, w, anim_h);
    let can_show_glass =
        !tokens.high_contrast && tokens.allow_transparency && input.surface_opacity < 0.99;
    if can_show_glass && let Some(backdrop) = input.backdrop {
        scene.push(DrawOp::FillRoundedBitmap {
            bitmap: backdrop.bitmap,
            src: backdrop.src,
            dest: bounds,
            radius: tokens.radii.lg,
            opacity: 1.0,
        });
    }

    let bg = if tokens.high_contrast {
        tokens.surface_bg
    } else {
        scale_alpha(tokens.surface_bg, input.surface_opacity)
    };
    scene.push(DrawOp::FillRoundedRect {
        rect: bounds,
        radius: tokens.radii.lg,
        color: bg,
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: Rect::new(0.5, 0.5, (w - 1.0).max(1.0), (anim_h - 1.0).max(1.0)),
        radius: tokens.radii.lg,
        stroke_width: if input.drag_over_box { 2.0 } else { 1.0 },
        color: if input.drag_over_box {
            tokens.accent
        } else {
            tokens.border_subtle
        },
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_title_bar(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    header_h: f32,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
    in_tab_mode: bool,
) -> f32 {
    let w = input.width.max(160.0);
    let eff_h = if in_tab_mode {
        BOX_HEADER_HEIGHT_DIP
    } else {
        header_h.max(BOX_HEADER_HEIGHT_DIP)
    };
    let header = Rect::new(0.0, 0.0, w, eff_h);
    hit.entries.push(HitRectEntry {
        rect: header,
        target: BoxHitTarget::TitleBar,
        grants_focus: false,
    });

    let btn_size = 24.0;
    let btn_y = ((eff_h - btn_size) * 0.5).max(4.0);
    let menu_btn = mirror_rect(w, Rect::new(w - 32.0, btn_y, btn_size, btn_size), dir);
    let rollup_btn = mirror_rect(w, Rect::new(w - 60.0, btn_y, btn_size, btn_size), dir);
    let filter_btn = mirror_rect(w, Rect::new(w - 88.0, btn_y, btn_size, btn_size), dir);
    push_action_icons(
        scene,
        tokens,
        menu_btn,
        rollup_btn,
        filter_btn,
        input.rolled_up,
    );
    for (rect, target) in [
        (filter_btn, BoxHitTarget::FilterButton),
        (rollup_btn, BoxHitTarget::RollupButton),
        (menu_btn, BoxHitTarget::MenuButton),
    ] {
        hit.entries.push(HitRectEntry {
            rect,
            target,
            grants_focus: true,
        });
    }

    if in_tab_mode {
        return build_tab_strip(input, tokens, dir, locale, 4.0, scene, hit);
    }
    let title_h = (eff_h - 12.0).max(24.0);
    let title_rect = mirror_rect(w, Rect::new(12.0, 6.0, (w - 108.0).max(40.0), title_h), dir);
    push_title_text(input.title, title_rect, tokens, dir, locale, scene);
    eff_h
}

fn push_title_text(
    title: &str,
    bounds: Rect,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: title.to_owned(),
            bounds,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: tokens.title_font_size_dip.clamp(8.0, 32.0) * tokens.text_scale,
                weight: FontWeight::SemiBold,
                color: tokens.text_primary,
                align: TextAlign::Leading,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
}

fn push_action_icons(
    scene: &mut FrameScene,
    tokens: &DesignTokens,
    menu_btn: Rect,
    rollup_btn: Rect,
    filter_btn: Rect,
    rolled_up: bool,
) {
    let fg = tokens.text_secondary;
    let fc = Point::new(filter_btn.x + 10.0, filter_btn.y + 10.0);
    scene.push(DrawOp::StrokeCircle {
        center: fc,
        radius: 4.5,
        stroke_width: 1.5,
        color: fg,
    });
    scene.push(DrawOp::DrawLine {
        p0: Point::new(fc.x + 3.2, fc.y + 3.2),
        p1: Point::new(fc.x + 7.0, fc.y + 7.0),
        stroke_width: 1.5,
        color: fg,
    });

    let rx = rollup_btn.x + 12.0;
    let ry = rollup_btn.y + 12.0;
    let dy = if rolled_up { 3.0 } else { -3.0 };
    scene.push(DrawOp::DrawLine {
        p0: Point::new(rx - 4.5, ry + dy),
        p1: Point::new(rx, ry - dy),
        stroke_width: 1.6,
        color: fg,
    });
    scene.push(DrawOp::DrawLine {
        p0: Point::new(rx, ry - dy),
        p1: Point::new(rx + 4.5, ry + dy),
        stroke_width: 1.6,
        color: fg,
    });

    for dx in [-4.5f32, 0.0, 4.5] {
        let cx = menu_btn.x + 12.0 + dx;
        let cy = menu_btn.y + 12.0;
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(cx - 1.5, cy - 1.5, 3.0, 3.0),
            radius: 1.5,
            color: fg,
        });
    }
}
