//! Tab strip and instant filter bar scene builders for [`super::box_scene`].

use deskr_core::TitleVisibility;

use crate::LayoutDirection;
use crate::box_hit::{BoxHitMap, BoxHitTarget, HitRectEntry};
use crate::box_scene::{
    BOX_FILTER_HEIGHT_DIP, BOX_TAB_STRIP_HEIGHT_DIP, BoxSceneInput, BoxTabPillView, scale_alpha,
};
use crate::geometry::{Point, Rect, mirror_rect};
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::DesignTokens;

const TAB_STRIP_START_X: f32 = 12.0;
const TAB_GAP_DIP: f32 = 4.0;
const TAB_PILL_HEIGHT_DIP: f32 = 24.0;
const ADD_TAB_BTN_SIZE_DIP: f32 = 24.0;
const MIN_TAB_PILL_W: f32 = 44.0;

pub(crate) fn build_tab_strip(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    top_y: f32,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) -> f32 {
    let w = input.width.max(160.0);
    let max_x = if input.title_visibility == TitleVisibility::InTabMode {
        (w - 96.0).max(80.0)
    } else {
        w - 12.0
    };
    let tabs_budget = (max_x - TAB_STRIP_START_X - ADD_TAB_BTN_SIZE_DIP - TAB_GAP_DIP).max(40.0);
    let visible = layout_visible_tabs(input.tabs, input.active_tab, tabs_budget);
    let mut cursor_x = TAB_STRIP_START_X;
    for (tab, pill_w) in visible {
        let logical = Rect::new(cursor_x, top_y, pill_w, TAB_PILL_HEIGHT_DIP);
        let pill = mirror_rect(w, logical, dir);
        push_tab_pill(input, tokens, dir, locale, tab, pill, scene, hit);
        cursor_x += pill_w + TAB_GAP_DIP;
    }
    if cursor_x + ADD_TAB_BTN_SIZE_DIP <= max_x + 0.5 {
        let add_logical = Rect::new(cursor_x, top_y, ADD_TAB_BTN_SIZE_DIP, TAB_PILL_HEIGHT_DIP);
        let add_rect = mirror_rect(w, add_logical, dir);
        push_add_tab_button(tokens, add_rect, scene, hit);
    }
    top_y + BOX_TAB_STRIP_HEIGHT_DIP
}

fn layout_visible_tabs<'a>(
    tabs: &'a [BoxTabPillView<'a>],
    active_tab: deskr_core::TabId,
    budget: f32,
) -> Vec<(&'a BoxTabPillView<'a>, f32)> {
    if tabs.is_empty() {
        return Vec::new();
    }
    let ideal: Vec<f32> = tabs
        .iter()
        .map(|t| ((t.label.chars().count() as f32) * 7.5 + 22.0).clamp(52.0, 132.0))
        .collect();
    let total_gaps = TAB_GAP_DIP * (tabs.len().saturating_sub(1) as f32);
    let total_ideal: f32 = ideal.iter().sum::<f32>() + total_gaps;
    if total_ideal <= budget {
        return tabs.iter().zip(ideal).collect();
    }
    let min_total = MIN_TAB_PILL_W * (tabs.len() as f32) + total_gaps;
    if min_total <= budget {
        let avail_excess = (budget - min_total).max(0.0);
        let ideal_excess: f32 = ideal.iter().map(|&iw| (iw - MIN_TAB_PILL_W).max(0.0)).sum();
        let ratio = if ideal_excess > 0.1 {
            (avail_excess / ideal_excess).clamp(0.0, 1.0)
        } else {
            0.0
        };
        return tabs
            .iter()
            .zip(ideal)
            .map(|(t, iw)| (t, MIN_TAB_PILL_W + (iw - MIN_TAB_PILL_W).max(0.0) * ratio))
            .collect();
    }
    window_tabs_around_active(tabs, active_tab, budget)
}

fn window_tabs_around_active<'a>(
    tabs: &'a [BoxTabPillView<'a>],
    active_tab: deskr_core::TabId,
    budget: f32,
) -> Vec<(&'a BoxTabPillView<'a>, f32)> {
    let max_count = ((budget + TAB_GAP_DIP) / (MIN_TAB_PILL_W + TAB_GAP_DIP))
        .floor()
        .max(1.0) as usize;
    let count = max_count.min(tabs.len());
    let active_idx = tabs.iter().position(|t| t.id == active_tab).unwrap_or(0);
    let end = (active_idx + 1).max(count).min(tabs.len());
    let start = end.saturating_sub(count);
    let gaps = TAB_GAP_DIP * (count.saturating_sub(1) as f32);
    let pill_w = ((budget - gaps) / (count as f32)).clamp(MIN_TAB_PILL_W, 132.0);
    tabs[start..end].iter().map(|t| (t, pill_w)).collect()
}

fn push_add_tab_button(
    tokens: &DesignTokens,
    rect: Rect,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) {
    scene.push(DrawOp::FillRoundedRect {
        rect,
        radius: tokens.radii.sm,
        color: scale_alpha(tokens.hover_bg, 0.72),
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: Rect::new(
            rect.x + 0.5,
            rect.y + 0.5,
            (rect.width - 1.0).max(1.0),
            (rect.height - 1.0).max(1.0),
        ),
        radius: tokens.radii.sm,
        stroke_width: 1.0,
        color: tokens.border_subtle,
    });
    let cx = rect.x + rect.width * 0.5;
    let cy = rect.y + rect.height * 0.5;
    let arm = 4.5;
    let fg = tokens.text_secondary;
    scene.push(DrawOp::DrawLine {
        p0: Point::new(cx - arm, cy),
        p1: Point::new(cx + arm, cy),
        stroke_width: 1.5,
        color: fg,
    });
    scene.push(DrawOp::DrawLine {
        p0: Point::new(cx, cy - arm),
        p1: Point::new(cx, cy + arm),
        stroke_width: 1.5,
        color: fg,
    });
    hit.entries.push(HitRectEntry {
        rect,
        target: BoxHitTarget::AddTabButton,
        grants_focus: true,
    });
}

#[allow(clippy::too_many_arguments)]
fn push_tab_pill(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    tab: &BoxTabPillView<'_>,
    pill: Rect,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) {
    let is_active = tab.id == input.active_tab;
    scene.push(DrawOp::FillRoundedRect {
        rect: pill,
        radius: tokens.radii.sm,
        color: if is_active {
            tokens.selected_bg
        } else {
            tokens.hover_bg
        },
    });
    if is_active {
        push_active_tab_chrome(input, tokens, pill, scene);
    }
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: tab.label.to_owned(),
            bounds: Rect::new(pill.x + 6.0, pill.y + 3.0, pill.width - 12.0, 18.0),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 11.5 * tokens.text_scale,
                weight: if is_active {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                },
                color: if is_active {
                    tokens.text_primary
                } else {
                    tokens.text_secondary
                },
                align: TextAlign::Center,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
    hit.entries.push(HitRectEntry {
        rect: pill,
        target: BoxHitTarget::TabPill(tab.id),
        grants_focus: true,
    });
}

fn push_active_tab_chrome(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    pill: Rect,
    scene: &mut FrameScene,
) {
    let ind_w = (pill.width - 12.0) * input.tab_switch_progress.clamp(0.2, 1.0);
    let ind_x = pill.x + (pill.width - ind_w) * 0.5;
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(ind_x, pill.bottom() - 2.5, ind_w, 2.5),
        radius: 1.25,
        color: tokens.accent,
    });
    if input.tab_renaming {
        scene.push(DrawOp::StrokeRoundedRect {
            rect: Rect::new(
                pill.x + 0.5,
                pill.y + 0.5,
                pill.width - 1.0,
                pill.height - 1.0,
            ),
            radius: tokens.radii.sm,
            stroke_width: 1.25,
            color: tokens.accent,
        });
    }
}

pub(crate) fn build_filter_bar(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    top_y: f32,
    scene: &mut FrameScene,
    hit: &mut BoxHitMap,
) -> f32 {
    let w = input.width.max(160.0);
    let bar = mirror_rect(
        w,
        Rect::new(12.0, top_y + 2.0, (w - 24.0).max(40.0), 22.0),
        dir,
    );
    let border = if input.filter_focused {
        tokens.accent
    } else {
        tokens.border_subtle
    };
    scene.push(DrawOp::FillRoundedRect {
        rect: bar,
        radius: tokens.radii.sm,
        color: tokens.card_bg,
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: bar,
        radius: tokens.radii.sm,
        stroke_width: 1.0,
        color: border,
    });
    scene.push(filter_text_op(input, tokens, dir, locale, bar));
    hit.entries.push(HitRectEntry {
        rect: bar,
        target: BoxHitTarget::FilterInput,
        grants_focus: true,
    });
    top_y + BOX_FILTER_HEIGHT_DIP
}

fn filter_text_op(
    input: &BoxSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    bar: Rect,
) -> DrawOp {
    let empty = input.filter_text.is_empty();
    let text = if empty {
        input.filter_placeholder
    } else {
        input.filter_text
    };
    let text_color = if empty {
        tokens.text_secondary
    } else {
        tokens.text_primary
    };
    DrawOp::DrawText {
        request: TextRequest {
            text: text.to_owned(),
            bounds: Rect::new(bar.x + 8.0, bar.y + 3.0, (bar.width - 16.0).max(10.0), 16.0),
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 11.5 * tokens.text_scale,
                weight: FontWeight::Regular,
                color: text_color,
                align: TextAlign::Leading,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    }
}
