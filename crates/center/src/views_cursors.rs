//! `Cursors` view inside Control Center (live multi-role preview, OSS gallery, size, overrides, restore).

use deskr_core::{BUILTIN_VECTOR_PACK_ID, CursorPackManifest, CursorRole};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, DrawOp, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::state_sync::{CURSOR_CARD_ROLES, CURSOR_PREVIEW_ROLES};
use crate::ui_cards::{
    GalleryCardSpec, draw_cursor_vector_fallback, draw_gallery_card, gallery_card_height,
};
use crate::views_cursors_opts::{draw_per_role_and_pack_io, draw_size_and_overlays};

pub(crate) fn build_cursors_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(26.0)),
        &cat.center.cursors_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(32.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(22.0)), banner);
        y += ctx.line_h(26.0);
    }
    y = draw_live_cursor_preview(state, cat, body, y, ctx);
    y = draw_stage_action_row(state, cat, body, y, ctx);
    y = draw_cursor_gallery(state, cat, body, y, ctx);
    y = draw_size_and_overlays(state, cat, body, y, ctx);
    draw_per_role_and_pack_io(state, cat, body, y, ctx);
}

fn find_pack<'a>(state: &'a CenterState, pack_id: &str) -> Option<&'a CursorPackManifest> {
    state
        .available_cursor_packs
        .iter()
        .find(|p| p.id == pack_id)
}

fn draw_live_cursor_preview(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let preview_id = state.effective_preview_cursor_pack();
    let is_active = state.config.cursors.enabled && state.config.cursors.active_pack == preview_id;
    let hdr_h = ctx.line_h(22.0);
    let pad_h = 56.0;
    let lbl_h = ctx.line_h(18.0);
    let card_h = 12.0 + hdr_h + 6.0 + pad_h + 6.0 + lbl_h + 10.0;
    draw_cursor_stage_card_chrome(body, y, card_h, is_active, ctx);

    let pack_name = find_pack(state, preview_id).map_or(preview_id, |m| m.name.as_str());
    let badge = if is_active {
        &cat.center.active_badge
    } else {
        &cat.center.previewing_badge
    };
    let summary = format!(
        "{}: {pack_name} ({badge} | {} px | 17 {})",
        cat.center.cur_preview, state.config.cursors.size_px, cat.center.cur_roles_unit
    );
    ctx.push_text(
        Rect::new(
            body.x + 14.0,
            y + 10.0,
            (body.width - 28.0).max(80.0),
            hdr_h,
        ),
        &summary,
        12.5,
        true,
        ctx.tokens.text_primary,
    );

    let pad_y = y + 12.0 + hdr_h + 6.0;
    draw_split_cursor_stage(state, preview_id, body, pad_y, pad_h, ctx);
    ctx.push_text(
        Rect::new(
            body.x + 14.0,
            pad_y + pad_h + 4.0,
            (body.width - 28.0).max(80.0),
            lbl_h,
        ),
        "Arrow  |  Hand  |  IBeam  (Light)     Wait  |  Crosshair  |  Resize  (Dark)",
        11.0,
        false,
        ctx.tokens.text_secondary,
    );
    y + card_h + 10.0
}

fn draw_cursor_stage_card_chrome(
    body: Rect,
    y: f32,
    card_h: f32,
    is_active: bool,
    ctx: &mut UiCtx<'_>,
) {
    let card = mirror_rect(
        ctx.container_w,
        Rect::new(body.x, y, body.width, card_h),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: card,
        radius: ctx.tokens.radii.lg,
        color: ctx.tokens.card_bg,
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: card,
        radius: ctx.tokens.radii.lg,
        stroke_width: if is_active { 1.2 } else { 1.8 },
        color: if is_active {
            ctx.tokens.border_subtle
        } else {
            ctx.tokens.accent
        },
    });
}

fn draw_split_cursor_stage(
    state: &CenterState,
    pack_id: &str,
    body: Rect,
    pad_y: f32,
    pad_h: f32,
    ctx: &mut UiCtx<'_>,
) {
    let inner_w = (body.width - 28.0).max(120.0);
    let half_w = (inner_w - 8.0) * 0.5;
    let light_logical = Rect::new(body.x + 14.0, pad_y, half_w, pad_h);
    let dark_logical = Rect::new(body.x + 14.0 + half_w + 8.0, pad_y, half_w, pad_h);
    for (r_log, fill) in [
        (light_logical, Color::rgb(241, 245, 249)),
        (dark_logical, Color::rgb(24, 26, 33)),
    ] {
        let r = mirror_rect(ctx.container_w, r_log, ctx.dir);
        ctx.scene.push(DrawOp::FillRoundedRect {
            rect: r,
            radius: ctx.tokens.radii.md,
            color: fill,
        });
        ctx.scene.push(DrawOp::StrokeRoundedRect {
            rect: r,
            radius: ctx.tokens.radii.md,
            stroke_width: 1.0,
            color: ctx.tokens.border_subtle,
        });
    }
    let sz = (f32::from(state.config.cursors.size_px) * 0.75).clamp(26.0, 42.0);
    for (idx, role) in CURSOR_PREVIEW_ROLES.into_iter().enumerate() {
        let (base, fg) = if idx < 3 {
            (light_logical, Color::rgb(15, 23, 42))
        } else {
            (dark_logical, Color::rgb(248, 250, 252))
        };
        let slot_w = base.width / 3.0;
        let local_i = (idx % 3) as f32;
        let cx = base.x + slot_w * (local_i + 0.5) - sz * 0.5;
        let cy = base.y + (pad_h - sz) * 0.5;
        draw_role_preview_slot(state, pack_id, role, 48, Rect::new(cx, cy, sz, sz), fg, ctx);
    }
}

fn draw_role_preview_slot(
    state: &CenterState,
    pack_id: &str,
    role: CursorRole,
    cache_px: u32,
    logical_dest: Rect,
    fallback_fg: Color,
    ctx: &mut UiCtx<'_>,
) {
    let dest = mirror_rect(ctx.container_w, logical_dest, ctx.dir);
    if let Some(bmp) = state.cursor_thumb(pack_id, role, cache_px) {
        ctx.scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest,
            opacity: 1.0,
        });
    } else {
        draw_cursor_vector_fallback(ctx, dest, role, fallback_fg, ctx.tokens.accent);
    }
}

fn draw_stage_action_row(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let preview_id = state.effective_preview_cursor_pack();
    let needs_apply =
        !state.config.cursors.enabled || state.config.cursors.active_pack != preview_id;
    let mut row = FlowRow::new(body.x, y, body.right(), ctx.row_h(34.0), 8.0, 8.0);
    ctx.push_button(
        row.next_rect(180.0),
        &cat.center.cur_apply_theme,
        needs_apply,
        CenterAction::ApplyPreviewedCursorPack,
    );
    ctx.push_button(
        row.next_rect(192.0),
        &cat.center.cur_restore_defaults,
        false,
        CenterAction::RestoreDefaultCursors,
    );
    ctx.push_button(
        row.next_rect(180.0),
        &cat.center.cur_enable,
        state.config.cursors.enabled,
        CenterAction::ToggleCursorsEnabled,
    );
    row.finish_y(14.0)
}

fn draw_cursor_gallery(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.center.cur_gallery_heading,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(28.0);

    let thumb_h = 48.0;
    let card_h = gallery_card_height(ctx, thumb_h);
    let mut grid = FlowRow::new(body.x, y, body.right(), card_h, 10.0, 10.0);
    let preview_id = state.effective_preview_cursor_pack();

    for pack in &state.available_cursor_packs {
        let is_active = state.config.cursors.enabled && state.config.cursors.active_pack == pack.id;
        let is_previewed = preview_id == pack.id;
        let title = if pack.id == BUILTIN_VECTOR_PACK_ID {
            cat.center.cur_pack_vector.clone()
        } else {
            pack.name.clone()
        };
        let meta = if is_active {
            format!("{} | {}", pack.license, cat.center.active_badge)
        } else {
            format!("{} | {}", pack.license, pack.author)
        };
        let card_rect = grid.next_rect(194.0);
        let pid = pack.id.clone();
        draw_gallery_card(
            ctx,
            card_rect,
            GalleryCardSpec {
                thumb_h,
                meta_text: &meta,
                button_label: &title,
                is_previewed,
                is_active,
                action: CenterAction::PreviewCursorPack(pid.clone()),
            },
            |c, thumb| draw_cursor_card_thumb(state, &pid, thumb, c),
        );
    }
    grid.finish_y(16.0)
}

fn draw_cursor_card_thumb(state: &CenterState, pack_id: &str, thumb: Rect, ctx: &mut UiCtx<'_>) {
    let half = thumb.width * 0.5;
    let l_rect = mirror_rect(
        ctx.container_w,
        Rect::new(thumb.x, thumb.y, half, thumb.height),
        ctx.dir,
    );
    let d_rect = mirror_rect(
        ctx.container_w,
        Rect::new(thumb.x + half, thumb.y, half, thumb.height),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: l_rect,
        radius: ctx.tokens.radii.sm,
        color: Color::rgb(241, 245, 249),
    });
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: d_rect,
        radius: ctx.tokens.radii.sm,
        color: Color::rgb(24, 26, 33),
    });
    let slot_w = thumb.width / 3.0;
    for (idx, role) in CURSOR_CARD_ROLES.into_iter().enumerate() {
        let sx = thumb.x + slot_w * (idx as f32 + 0.5) - 14.0;
        let sy = thumb.y + (thumb.height - 28.0) * 0.5;
        let fg = if idx == 0 {
            Color::rgb(15, 23, 42)
        } else {
            Color::rgb(248, 250, 252)
        };
        draw_role_preview_slot(
            state,
            pack_id,
            role,
            32,
            Rect::new(sx, sy, 28.0, 28.0),
            fg,
            ctx,
        );
    }
}
