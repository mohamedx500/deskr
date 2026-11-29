//! `Themes` view inside Control Center (`.deskrtheme` apply/revert/export & user-mode personalization).

use deskr_core::{TaskbarAlignment, builtin_theme_manifests};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, DrawOp, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};

pub(crate) fn build_themes_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(26.0)),
        &cat.center.themes_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(32.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(22.0)), banner);
        y += ctx.line_h(26.0);
    }
    y = draw_live_theme_preview(state, cat, body, y, ctx);
    y = draw_theme_presets_and_bundle_actions(state, cat, body, y, ctx);
    draw_personalization_controls(state, cat, body, y, ctx);
}

fn push_preview_rect(ctx: &mut UiCtx<'_>, rect: Rect, radius: f32, fill: Color, stroke: Color) {
    let r = mirror_rect(ctx.container_w, rect, ctx.dir);
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: r,
        radius,
        color: fill,
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: r,
        radius,
        stroke_width: 1.0,
        color: stroke,
    });
}

fn draw_live_theme_preview(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let w = body.width.min(400.0);
    let card_h = ctx.row_h(68.0).max(68.0);
    push_preview_rect(
        ctx,
        Rect::new(body.x, y, w, card_h),
        ctx.tokens.radii.md,
        ctx.tokens.card_bg,
        ctx.tokens.border_subtle,
    );
    let c = state.config.wallpaper.background_rgb;
    let swatch_col = Color::rgb(
        ((c >> 16) & 0xFF) as u8,
        ((c >> 8) & 0xFF) as u8,
        (c & 0xFF) as u8,
    );
    push_preview_rect(
        ctx,
        Rect::new(body.x + 12.0, y + 12.0, 56.0, card_h - 24.0),
        ctx.tokens.radii.sm,
        swatch_col,
        ctx.tokens.accent,
    );
    let lbl = state
        .config
        .themes
        .active_theme_id
        .as_deref()
        .unwrap_or(&cat.center.box_color_default);
    let summary = format!("{}: {lbl}", cat.center.th_preview_label);
    let tr = Rect::new(
        body.x + 80.0,
        y + 18.0,
        (w - 92.0).max(120.0),
        ctx.line_h(24.0),
    );
    ctx.push_text(tr, &summary, 12.5, false, ctx.tokens.text_primary);
    y + card_h + 10.0
}

fn draw_theme_presets_and_bundle_actions(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let themes: Vec<(String, String)> = state
        .theme_status
        .as_ref()
        .map(|s| s.available_themes.clone())
        .unwrap_or_else(|| {
            builtin_theme_manifests()
                .into_iter()
                .map(|m| (m.id, m.name))
                .collect()
        });
    let active = state.config.themes.active_theme_id.as_deref();
    let mut row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(32.0), 8.0, 8.0);
    for (id, name) in themes {
        ctx.push_button(
            row.next_rect(144.0),
            &name,
            active == Some(id.as_str()),
            CenterAction::ApplyTheme(id),
        );
    }
    y = row.finish_y(10.0);

    let mut b_row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(32.0), 8.0, 8.0);
    ctx.push_button(
        b_row.next_rect(176.0),
        &cat.center.th_import,
        false,
        CenterAction::ImportThemeBundle,
    );
    ctx.push_button(
        b_row.next_rect(176.0),
        &cat.center.th_revert,
        false,
        CenterAction::RevertTheme,
    );
    ctx.push_button(
        b_row.next_rect(180.0),
        &cat.center.th_export,
        false,
        CenterAction::ExportThemeBundle,
    );
    b_row.finish_y(14.0)
}

fn draw_personalization_controls(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.center.th_pers_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(28.0);
    let p = &state.config.themes.personalization;
    let w = body.width.min(400.0);
    let btn_h = ctx.row_h(30.0);
    ctx.push_button(
        Rect::new(body.x, y, w, btn_h),
        &cat.center.th_pers_enable,
        p.enabled,
        CenterAction::TogglePersonalizationEnabled,
    );
    y += btn_h + 8.0;
    draw_taskbar_and_icon_rows(state, cat, body, y, w, ctx);
}

fn draw_taskbar_and_icon_rows(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    w: f32,
    ctx: &mut UiCtx<'_>,
) {
    let p = &state.config.themes.personalization;
    let btn_h = ctx.row_h(30.0);
    let step_y = btn_h + 6.0;
    let mut al_row = FlowRow::new(body.x, y, body.x + body.width, btn_h, 8.0, 8.0);
    ctx.push_button(
        al_row.next_rect(164.0),
        &cat.center.th_taskbar_left,
        p.taskbar_alignment == Some(TaskbarAlignment::Left),
        CenterAction::SetTaskbarAlignment(TaskbarAlignment::Left),
    );
    ctx.push_button(
        al_row.next_rect(164.0),
        &cat.center.th_taskbar_center,
        p.taskbar_alignment == Some(TaskbarAlignment::Center),
        CenterAction::SetTaskbarAlignment(TaskbarAlignment::Center),
    );
    y = al_row.finish_y(10.0);

    ctx.push_button(
        Rect::new(body.x, y, w, btn_h),
        &cat.center.th_taskbar_autohide,
        p.taskbar_auto_hide.unwrap_or(false),
        CenterAction::ToggleTaskbarAutoHide,
    );
    y += step_y;
    ctx.push_button(
        Rect::new(body.x, y, w, btn_h),
        &cat.center.th_taskbar_transparency,
        p.taskbar_transparency.unwrap_or(true),
        CenterAction::ToggleTaskbarTransparency,
    );
    y += step_y;
    let cur_sz = p.desktop_icon_size_px.unwrap_or(48);
    ctx.push_button(
        Rect::new(body.x, y, w, btn_h),
        &format!("{}: {cur_sz} px", cat.center.th_icon_size),
        p.desktop_icon_size_px.is_some(),
        CenterAction::CycleDesktopIconSize,
    );
    y += step_y;
    let sp_lbl = p.desktop_icon_spacing_px.map_or_else(
        || cat.center.th_default_label.clone(),
        |v| format!("{v} px"),
    );
    ctx.push_button(
        Rect::new(body.x, y, w, btn_h),
        &format!("{}: {sp_lbl}", cat.center.th_icon_spacing),
        p.desktop_icon_spacing_px.is_some(),
        CenterAction::CycleDesktopIconSpacing,
    );
}
