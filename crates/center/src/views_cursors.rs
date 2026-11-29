//! `Cursors` view inside Control Center (live preview, packs, DPI size scaling, roles, overlays, restore).

use deskr_core::BUILTIN_VECTOR_PACK_ID;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};

pub(crate) fn build_cursors_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, 26.0),
        &cat.center.cursors_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += 32.0;
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, 22.0), banner);
        y += 26.0;
    }
    y = draw_live_cursor_preview(state, cat, body, y, ctx);
    y = draw_enable_and_pack_row(state, cat, body, y, ctx);
    y = draw_size_and_overlays(state, cat, body, y, ctx);
    draw_pack_actions(cat, body, y, ctx);
}

fn draw_live_cursor_preview(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let w = body.width.min(400.0);
    let card_logical = Rect::new(body.x, y, w, 72.0);
    let card = mirror_rect(ctx.container_w, card_logical, ctx.dir);
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: card,
        radius: ctx.tokens.radii.md,
        color: ctx.tokens.card_bg,
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: card,
        radius: ctx.tokens.radii.md,
        stroke_width: 1.0,
        color: ctx.tokens.border_subtle,
    });

    draw_preview_glyph(state, body, y, ctx);
    let summary = format!(
        "{}: {} ({} px, 17 {})",
        cat.center.cur_preview,
        state.config.cursors.active_pack,
        state.config.cursors.size_px,
        cat.center.cur_roles_unit
    );
    ctx.push_text(
        Rect::new(body.x + 76.0, y + 24.0, (w - 88.0).max(120.0), 22.0),
        &summary,
        12.5,
        false,
        ctx.tokens.text_primary,
    );
    y + 84.0
}

fn draw_preview_glyph(state: &CenterState, body: Rect, y: f32, ctx: &mut UiCtx<'_>) {
    let icon_box = mirror_rect(
        ctx.container_w,
        Rect::new(body.x + 16.0, y + 12.0, 48.0, 48.0),
        ctx.dir,
    );
    let cx = icon_box.x + 24.0;
    let cy = icon_box.y + 24.0;
    if state.config.cursors.spotlight_enabled || state.config.cursors.click_ripple_enabled {
        ctx.scene.push(DrawOp::StrokeCircle {
            center: Point::new(cx, cy),
            radius: 18.0,
            stroke_width: 2.0,
            color: ctx.tokens.accent,
        });
    }
    let scale = (f32::from(state.config.cursors.size_px) / 48.0).clamp(0.55, 1.35);
    let tip = Point::new(cx - 8.0 * scale, cy - 12.0 * scale);
    let btm = Point::new(cx - 8.0 * scale, cy + 12.0 * scale);
    let rgt = Point::new(cx + 10.0 * scale, cy + 4.0 * scale);
    let fg: Color = ctx.tokens.text_primary;
    for (p0, p1) in [(tip, btm), (btm, rgt), (rgt, tip)] {
        ctx.scene.push(DrawOp::DrawLine {
            p0,
            p1,
            stroke_width: 2.0,
            color: fg,
        });
    }
}

fn draw_enable_and_pack_row(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut row = FlowRow::new(body.x, y, body.x + body.width, 32.0, 8.0, 8.0);
    ctx.push_button(
        row.next_rect(180.0),
        &cat.center.cur_enable,
        state.config.cursors.enabled,
        CenterAction::ToggleCursorsEnabled,
    );
    let packs: Vec<String> = state
        .cursor_status
        .as_ref()
        .map(|s| s.available_packs.clone())
        .unwrap_or_else(|| vec![BUILTIN_VECTOR_PACK_ID.to_owned()]);
    for pack_id in packs {
        let lbl = if pack_id == BUILTIN_VECTOR_PACK_ID {
            cat.center.cur_pack_vector.clone()
        } else {
            pack_id.clone()
        };
        ctx.push_button(
            row.next_rect(180.0),
            &lbl,
            state.config.cursors.active_pack == pack_id,
            CenterAction::SelectCursorPack(pack_id),
        );
    }
    y = row.finish_y(12.0);
    y
}

fn draw_size_and_overlays(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, body.width, 22.0),
        &cat.center.cur_size_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    y += 26.0;
    let mut sz_row = FlowRow::new(body.x, y, body.x + body.width, 30.0, 8.0, 8.0);
    for sz in [32u16, 48, 64, 96] {
        ctx.push_button(
            sz_row.next_rect(88.0),
            &format!("{sz} px"),
            state.config.cursors.size_px == sz,
            CenterAction::SetCursorSize(sz),
        );
    }
    y = sz_row.finish_y(12.0);

    let w = body.width.min(400.0);
    ctx.push_button(
        Rect::new(body.x, y, w, 30.0),
        &cat.center.cur_click_ripple,
        state.config.cursors.click_ripple_enabled,
        CenterAction::ToggleCursorRipple,
    );
    y += 36.0;
    ctx.push_button(
        Rect::new(body.x, y, w, 30.0),
        &cat.center.cur_spotlight,
        state.config.cursors.spotlight_enabled,
        CenterAction::ToggleCursorSpotlight,
    );
    y + 42.0
}

fn draw_pack_actions(cat: &LocaleCatalog, body: Rect, y: f32, ctx: &mut UiCtx<'_>) {
    let mut row = FlowRow::new(body.x, y, body.x + body.width, 32.0, 8.0, 8.0);
    ctx.push_button(
        row.next_rect(180.0),
        &cat.center.cur_export_pack,
        false,
        CenterAction::ExportCursorPack,
    );
    ctx.push_button(
        row.next_rect(204.0),
        &cat.center.cur_restore_defaults,
        false,
        CenterAction::RestoreDefaultCursors,
    );
}
