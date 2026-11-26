//! Item grid/list rendering, scrollbar, and resize edge hit areas for [`super::box_scene`].

use deskr_core::{RectDip, ViewMode, compute_item_slots};

use crate::LayoutDirection;
use crate::box_hit::{BoxHitMap, BoxHitTarget, HitRectEntry, ResizeEdgeKind};
use crate::box_scene::{BoxItemView, BoxSceneInput, scale_alpha};
use crate::geometry::{Point, Rect, mirror_rect};
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};

pub(crate) fn build_items_area(
    input: &BoxSceneInput<'_>,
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
                    item, r, slot.index, input.view, tokens, dir, locale, scene, hit,
                );
            }
        }
    }
    if let Some(rb) = input.rubber_band {
        draw_rubber_band(rb, tokens, scene);
    }
    scene.push(DrawOp::PopClip);
    let max_bottom = slots.iter().map(|s| s.rect_dip.bottom()).reduce(f32::max);
    let total_h = max_bottom
        .map(|b| (b - content.y + input.scroll_offset_dip).max(content.height))
        .unwrap_or(content.height);
    if total_h > content.height + 1.0 {
        draw_scrollbar(
            w,
            content,
            total_h,
            input.scroll_offset_dip,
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
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: hint.to_owned(),
            bounds: Rect::new(
                content.x + 8.0,
                content.y + 16.0,
                (content.width - 16.0).max(20.0),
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
    draw_item_icon(item, icon_rect, tokens, scene);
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
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) {
    let item_opacity = if item.is_missing { 0.45 } else { 1.0 };
    if let Some(bmp) = item.icon {
        scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: icon_rect,
            opacity: item_opacity,
        });
    } else {
        scene.push(DrawOp::FillRoundedRect {
            rect: icon_rect,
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
        Rect::new(
            r.x + 2.0,
            icon_rect.bottom() + 2.0,
            (r.width - 4.0).max(12.0),
            22.0,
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
            single_line: true,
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
    hit.entries.push(HitRectEntry {
        rect: track,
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

pub(crate) fn push_action_icons(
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

    for i in [-3.5f32, 0.0, 3.5] {
        scene.push(DrawOp::DrawLine {
            p0: Point::new(menu_btn.x + 6.0, menu_btn.y + 12.0 + i),
            p1: Point::new(menu_btn.x + 18.0, menu_btn.y + 12.0 + i),
            stroke_width: 1.5,
            color: fg,
        });
    }
}
