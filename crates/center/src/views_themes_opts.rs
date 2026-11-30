//! User-mode taskbar & desktop icon personalization section for `views_themes`.

use deskr_core::TaskbarAlignment;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::draw_section_frame;

pub(crate) fn draw_personalization_controls(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let mut cy = y + 10.0;
    ctx.push_text(
        Rect::new(inner_x, cy, (body.width - 28.0).max(80.0), ctx.line_h(22.0)),
        &cat.center.th_pers_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(26.0);
    let p = &state.config.themes.personalization;
    let btn_h = ctx.row_h(30.0);
    let mut top_row = FlowRow::new(inner_x, cy, inner_r, btn_h, 8.0, 8.0);
    ctx.push_button(
        top_row.next_rect(236.0),
        &cat.center.th_pers_enable,
        p.enabled,
        CenterAction::TogglePersonalizationEnabled,
    );
    ctx.push_button(
        top_row.next_rect(152.0),
        &cat.center.th_taskbar_left,
        p.taskbar_alignment == Some(TaskbarAlignment::Left),
        CenterAction::SetTaskbarAlignment(TaskbarAlignment::Left),
    );
    ctx.push_button(
        top_row.next_rect(152.0),
        &cat.center.th_taskbar_center,
        p.taskbar_alignment == Some(TaskbarAlignment::Center),
        CenterAction::SetTaskbarAlignment(TaskbarAlignment::Center),
    );
    cy = top_row.finish_y(8.0);
    let end_y = draw_personalization_sub_row(p, cat, inner_x, cy, inner_r, btn_h, ctx);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
}

fn draw_personalization_sub_row(
    p: &deskr_core::PersonalizationConfig,
    cat: &LocaleCatalog,
    inner_x: f32,
    cy: f32,
    inner_r: f32,
    btn_h: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut sub_row = FlowRow::new(inner_x, cy, inner_r, btn_h, 8.0, 8.0);
    ctx.push_button(
        sub_row.next_rect(180.0),
        &cat.center.th_taskbar_autohide,
        p.taskbar_auto_hide.unwrap_or(false),
        CenterAction::ToggleTaskbarAutoHide,
    );
    ctx.push_button(
        sub_row.next_rect(180.0),
        &cat.center.th_taskbar_transparency,
        p.taskbar_transparency.unwrap_or(true),
        CenterAction::ToggleTaskbarTransparency,
    );
    let cur_sz = p.desktop_icon_size_px.unwrap_or(48);
    ctx.push_button(
        sub_row.next_rect(188.0),
        &format!("{}: {cur_sz} px", cat.center.th_icon_size),
        p.desktop_icon_size_px.is_some(),
        CenterAction::CycleDesktopIconSize,
    );
    let sp_lbl = p.desktop_icon_spacing_px.map_or_else(
        || cat.center.th_default_label.clone(),
        |v| format!("{v} px"),
    );
    ctx.push_button(
        sub_row.next_rect(196.0),
        &format!("{}: {sp_lbl}", cat.center.th_icon_spacing),
        p.desktop_icon_spacing_px.is_some(),
        CenterAction::CycleDesktopIconSpacing,
    );
    sub_row.finish_y(12.0)
}
