//! Pointer size, overlay toggles, per-role overrides, and pack I/O sections for `views_cursors`.

use std::path::Path;

use deskr_core::CursorRole;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::draw_section_frame;

pub(crate) fn draw_size_and_overlays(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let mut cy = y + 10.0;
    ctx.push_text(
        Rect::new(inner_x, cy, (body.width - 28.0).max(80.0), ctx.line_h(22.0)),
        &cat.center.cur_size_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(26.0);
    let mut sz_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(30.0), 8.0, 8.0);
    for sz in [32u16, 48, 64, 96] {
        ctx.push_button(
            sz_row.next_rect(86.0),
            &format!("{sz} px"),
            state.config.cursors.size_px == sz,
            CenterAction::SetCursorSize(sz),
        );
    }
    cy = sz_row.finish_y(8.0);
    let mut fx_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(30.0), 8.0, 8.0);
    ctx.push_button(
        fx_row.next_rect(220.0),
        &cat.center.cur_click_ripple,
        state.config.cursors.click_ripple_enabled,
        CenterAction::ToggleCursorRipple,
    );
    ctx.push_button(
        fx_row.next_rect(220.0),
        &cat.center.cur_spotlight,
        state.config.cursors.spotlight_enabled,
        CenterAction::ToggleCursorSpotlight,
    );
    let end_y = fx_row.finish_y(12.0);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
    end_y + 12.0
}

pub(crate) fn draw_per_role_and_pack_io(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let mut cy = y + 10.0;
    let ovr_count = state.config.cursors.per_role_overrides.len();
    ctx.push_text(
        Rect::new(inner_x, cy, (body.width - 28.0).max(80.0), ctx.line_h(22.0)),
        &format!("{} ({ovr_count})", cat.center.cur_roles_heading),
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(26.0);
    let role = state.selected_cursor_role;
    let role_idx = CursorRole::ALL.iter().position(|&r| r == role).unwrap_or(0);
    let active_override = state.config.cursors.per_role_overrides.get(role.key_name());
    let mut row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(30.0), 8.0, 8.0);
    ctx.push_button(
        row.next_rect(176.0),
        &format!("{} ({}/17)", role.reg_value_name(), role_idx + 1),
        false,
        CenterAction::CycleCursorRole,
    );
    ctx.push_button(
        row.next_rect(112.0),
        &cat.center.cur_role_set,
        active_override.is_some(),
        CenterAction::PickCursorRoleOverride,
    );
    ctx.push_button(
        row.next_rect(96.0),
        &cat.center.cur_role_clear,
        false,
        CenterAction::ClearCursorRoleOverride,
    );
    cy = row.finish_y(6.0);
    let status = active_override
        .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
        .unwrap_or(&cat.center.cur_role_using_pack);
    ctx.push_text(
        Rect::new(inner_x, cy, (body.width - 28.0).max(80.0), ctx.line_h(20.0)),
        status,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    cy += ctx.line_h(24.0);
    let end_y = draw_pack_io_row(cat, inner_x, cy, inner_r, ctx);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
}

fn draw_pack_io_row(
    cat: &LocaleCatalog,
    inner_x: f32,
    cy: f32,
    inner_r: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut io_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(32.0), 8.0, 8.0);
    ctx.push_button(
        io_row.next_rect(172.0),
        &cat.center.cur_import_pack,
        false,
        CenterAction::ImportCursorPack,
    );
    ctx.push_button(
        io_row.next_rect(172.0),
        &cat.center.cur_export_pack,
        false,
        CenterAction::ExportCursorPack,
    );
    io_row.finish_y(12.0)
}
