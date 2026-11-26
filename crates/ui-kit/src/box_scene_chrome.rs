//! Tab strip and instant filter bar scene builders for [`super::box_scene`].

use deskr_core::TitleVisibility;

use crate::LayoutDirection;
use crate::box_hit::{BoxHitMap, BoxHitTarget, HitRectEntry};
use crate::box_scene::{
    BOX_FILTER_HEIGHT_DIP, BOX_TAB_STRIP_HEIGHT_DIP, BoxSceneInput, BoxTabPillView,
};
use crate::geometry::{Rect, mirror_rect};
use crate::scene::{DrawOp, FrameScene};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::DesignTokens;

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
    let mut cursor_x = 12.0f32;
    for tab in input.tabs {
        let pill_w = ((tab.label.chars().count() as f32) * 7.5 + 22.0).clamp(52.0, 132.0);
        if cursor_x + pill_w > max_x {
            break;
        }
        let logical = Rect::new(cursor_x, top_y, pill_w, 24.0);
        let pill = mirror_rect(w, logical, dir);
        push_tab_pill(input, tokens, dir, locale, tab, pill, scene, hit);
        cursor_x += pill_w + 4.0;
    }
    top_y + BOX_TAB_STRIP_HEIGHT_DIP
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
        let ind_w = (pill.width - 12.0) * input.tab_switch_progress.clamp(0.2, 1.0);
        let ind_x = pill.x + (pill.width - ind_w) * 0.5;
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(ind_x, pill.bottom() - 2.5, ind_w, 2.5),
            radius: 1.25,
            color: tokens.accent,
        });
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
