//! Item grid/list rendering, scrollbar, and resize edge hit areas for [`super::box_scene`].

use deskr_core::{
    DesktopIconStyleConfig, RectDip, ViewMode, compute_item_slots, compute_max_scroll_dip,
};

use crate::LayoutDirection;
use crate::box_hit::{BoxHitMap, BoxHitTarget, HitRectEntry, ResizeEdgeKind};
use crate::box_scene::{BoxItemView, BoxSceneInput, scale_alpha};
use crate::geometry::{Point, Rect, mirror_rect};
use crate::icon_style::draw_styled_icon_frame;
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_items_area(
    input: &BoxSceneInput<'_>,
    icon_style: &DesktopIconStyleConfig,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    content: Rect,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) {
    let w = input.width.max(160.0);
    let content_dip = RectDip::new(content.x, content.y, content.width, content.height);
    let slots = compute_item_slots(
        content_dip,
        input.items.len(),
        input.view,
        input.scroll_offset_dip,
        dir == LayoutDirection::Rtl,
    );
    scene.push(DrawOp::PushClip { rect: content });
    if input.items.is_empty() {
        draw_empty_hint(input.empty_hint, content, tokens, dir, locale, scene);
    } else {
        for (slot, item) in slots.iter().zip(input.items.iter()) {
            let r = Rect::new(
                slot.rect_dip.x,
                slot.rect_dip.y,
                slot.rect_dip.width,
                slot.rect_dip.height,
            );
            if r.bottom() >= content.y && r.y <= content.bottom() {
                draw_single_item(
                    item, r, slot.index, input.view, icon_style, tokens, dir, locale, scene, hit,
                );
            }
        }
    }
    if let Some(rb) = input.rubber_band {
        draw_rubber_band(rb, tokens, scene);
    }
    scene.push(DrawOp::PopClip);
    let max_scroll = compute_max_scroll_dip(content_dip, input.items.len(), input.view);
    hit.max_scroll_dip = max_scroll;
    hit.scrollbar_track = None;
    if max_scroll > 0.5 {
        let total_h = content.height + max_scroll;
        draw_scrollbar(
            w,
            content,
            total_h,
            input.scroll_offset_dip.clamp(0.0, max_scroll),
            tokens,
            dir,
            scene,
            hit,
        );
    }
}

fn draw_empty_hint(
    hint: &str,
    content: Rect,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let text_y = if content.height >= 92.0 {
        draw_empty_drop_badge(content, tokens, scene)
    } else {
        content.y + 12.0
    };
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: hint.to_owned(),
            bounds: Rect::new(
                content.x + 12.0,
                text_y,
                (content.width - 24.0).max(20.0),
                24.0,
            ),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 12.0 * tokens.text_scale,
                weight: FontWeight::Regular,
                color: tokens.text_secondary,
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
}

fn draw_empty_drop_badge(content: Rect, tokens: &DesignTokens, scene: &mut FrameScene) -> f32 {
    let zone = Rect::new(
        content.x + 8.0,
        content.y + 8.0,
        (content.width - 16.0).max(40.0),
        (content.height - 16.0).max(60.0),
    );
    scene.push(DrawOp::StrokeRoundedRect {
        rect: zone,
        radius: tokens.radii.md,
        stroke_width: 1.0,
        color: tokens.border_subtle,
    });
    let cx = zone.x + zone.width * 0.5;
    let cy = zone.y + (zone.height * 0.5 - 14.0).max(20.0);
    scene.push(DrawOp::StrokeCircle {
        center: Point::new(cx, cy),
        radius: 12.0,
        stroke_width: 1.4,
        color: tokens.accent,
    });
    scene.push(DrawOp::DrawLine {
        p0: Point::new(cx - 5.0, cy),
        p1: Point::new(cx + 5.0, cy),
        stroke_width: 1.6,
        color: tokens.accent,
    });
    scene.push(DrawOp::DrawLine {
        p0: Point::new(cx, cy - 5.0),
        p1: Point::new(cx, cy + 5.0),
        stroke_width: 1.6,
        color: tokens.accent,
    });
    cy + 18.0
}

fn draw_rubber_band(rb: Rect, tokens: &DesignTokens, scene: &mut FrameScene) {
    scene.push(DrawOp::FillRoundedRect {
        rect: rb,
        radius: 2.0,
        color: Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 48),
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: rb,
        radius: 2.0,
        stroke_width: 1.0,
        color: tokens.accent,
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_single_item(
    item: &BoxItemView<'_>,
    r: Rect,
    slot_idx: usize,
    view: &ViewMode,
    icon_style: &DesktopIconStyleConfig,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) {
    draw_item_chrome(item, r, tokens, scene);
    let icon_sz = f32::from(view.icon_size.dip());
    let is_list = view.kind == deskr_core::BoxViewKind::List;
    let icon_rect = compute_icon_rect(r, icon_sz, is_list, dir);
    draw_item_icon(item, icon_rect, icon_style, tokens, scene);
    if view.show_names || is_list {
        draw_item_label(
            item, r, icon_rect, icon_sz, is_list, tokens, dir, locale, scene,
        );
    }
    hit.item_rects.push((item.id, r));
    hit.entries.push(HitRectEntry {
        rect: r,
        target: BoxHitTarget::ItemTile {
            item_id: item.id,
            slot_idx,
            is_executable: item.is_executable,
        },
        grants_focus: true,
    });
}

fn draw_item_chrome(
    item: &BoxItemView<'_>,
    r: Rect,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) {
    if item.is_selected || item.is_drop_target {
        scene.push(DrawOp::FillRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            color: tokens.selected_bg,
        });
    } else if item.hover_alpha > 0.01 {
        scene.push(DrawOp::FillRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            color: scale_alpha(tokens.hover_bg, item.hover_alpha),
        });
    }
    if item.is_focused || item.is_renaming || item.is_drop_target {
        scene.push(DrawOp::StrokeRoundedRect {
            rect: r,
            radius: tokens.radii.sm,
            stroke_width: 1.25,
            color: tokens.accent,
        });
    }
}

fn compute_icon_rect(r: Rect, icon_sz: f32, is_list: bool, dir: LayoutDirection) -> Rect {
    if is_list {
        let sz = icon_sz.min(24.0);
        let x = if dir == LayoutDirection::Rtl {
            r.right() - sz - 6.0
        } else {
            r.x + 6.0
        };
        Rect::new(x, r.y + (r.height - sz) * 0.5, sz, sz)
    } else {
        Rect::new(r.x + (r.width - icon_sz) * 0.5, r.y + 4.0, icon_sz, icon_sz)
    }
}

fn draw_item_icon(
    item: &BoxItemView<'_>,
    icon_rect: Rect,
    icon_style: &DesktopIconStyleConfig,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) {
    let item_opacity = if item.is_missing { 0.45 } else { 1.0 };
    let inner_rect = draw_styled_icon_frame(icon_rect, icon_style, item_opacity, tokens, scene);
    if let Some(bmp) = item.icon {
        scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: inner_rect,
            opacity: item_opacity,
        });
    } else {
        scene.push(DrawOp::FillRoundedRect {
            rect: inner_rect,
            radius: tokens.radii.sm,
            color: scale_alpha(tokens.card_bg, item_opacity),
        });
    }
    if item.is_missing {
        scene.push(DrawOp::StrokeCircle {
            center: Point::new(icon_rect.right() - 4.0, icon_rect.y + 4.0),
            radius: 3.5,
            stroke_width: 1.4,
            color: tokens.warning_fg,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_item_label(
    item: &BoxItemView<'_>,
    r: Rect,
    icon_rect: Rect,
    icon_sz: f32,
    is_list: bool,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let text_rect = if is_list {
        let sz = icon_sz.min(24.0);
        let x = if dir == LayoutDirection::Rtl {
            r.x + 6.0
        } else {
            r.x + sz + 12.0
        };
        Rect::new(
            x,
            r.y + 4.0,
            (r.width - sz - 18.0).max(16.0),
            r.height - 8.0,
        )
    } else {
        let line_h = (11.0 * tokens.text_scale * 1.32).ceil();
        let avail_h = (r.bottom() - icon_rect.bottom() - 3.0).clamp(line_h, line_h * 2.0);
        Rect::new(
            r.x + 2.0,
            icon_rect.bottom() + 2.0,
            (r.width - 4.0).max(12.0),
            avail_h,
        )
    };
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: item.label.to_owned(),
            bounds: text_rect,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 11.0 * tokens.text_scale,
                weight: FontWeight::Regular,
                color: if item.is_missing {
                    tokens.warning_fg
                } else {
                    tokens.text_primary
                },
                align: if is_list {
                    TextAlign::Leading
                } else {
                    TextAlign::Center
                },
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: is_list,
        },
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_scrollbar(
    w: f32,
    content: Rect,
    total_h: f32,
    scroll_y: f32,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) {
    let track = mirror_rect(w, Rect::new(w - 10.0, content.y, 6.0, content.height), dir);
    scene.push(DrawOp::FillRoundedRect {
        rect: track,
        radius: 3.0,
        color: tokens.scrollbar_track,
    });
    let ratio = (content.height / total_h).clamp(0.1, 1.0);
    let thumb_h = (track.height * ratio).max(20.0);
    let max_scroll = (total_h - content.height).max(1.0);
    let progress = (scroll_y / max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + (track.height - thumb_h) * progress;
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(track.x, thumb_y, track.width, thumb_h),
        radius: 3.0,
        color: tokens.scrollbar_thumb,
    });
    let hit_track = mirror_rect(w, Rect::new(w - 14.0, content.y, 12.0, content.height), dir);
    hit.scrollbar_track = Some(track);
    hit.entries.push(HitRectEntry {
        rect: hit_track,
        target: BoxHitTarget::ScrollbarTrack,
        grants_focus: false,
    });
}

pub(crate) fn push_resize_hits(w: f32, h: f32, dir: LayoutDirection, hit: &mut BoxHitMap) {
    let edge = 5.0;
    let corner = mirror_rect(w, Rect::new(w - 14.0, h - 14.0, 14.0, 14.0), dir);
    let side_edge = if dir == LayoutDirection::Rtl {
        ResizeEdgeKind::Left
    } else {
        ResizeEdgeKind::Right
    };
    hit.entries.push(HitRectEntry {
        rect: mirror_rect(w, Rect::new(w - edge, 0.0, edge, h), dir),
        target: BoxHitTarget::ResizeEdge(side_edge),
        grants_focus: false,
    });
    hit.entries.push(HitRectEntry {
        rect: Rect::new(0.0, h - edge, w, edge),
        target: BoxHitTarget::ResizeEdge(ResizeEdgeKind::Bottom),
        grants_focus: false,
    });
    hit.entries.push(HitRectEntry {
        rect: corner,
        target: BoxHitTarget::ResizeEdge(ResizeEdgeKind::BottomCorner),
        grants_focus: false,
    });
}
