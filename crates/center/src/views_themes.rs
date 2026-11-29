//! `Themes` view inside Control Center (`.deskrtheme` apply/revert/export & user-mode personalization).

use deskr_core::{TaskbarAlignment, builtin_theme_manifests};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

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
        Rect::new(body.x, y, body.width, 26.0),
        &cat.center.themes_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += 32.0;
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, 22.0), banner);
        y += 26.0;
    }
    y = draw_theme_presets_and_bundle_actions(state, cat, body, y, ctx);
    draw_personalization_controls(state, cat, body, y, ctx);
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
    let mut row = FlowRow::new(body.x, y, body.x + body.width, 32.0, 8.0, 8.0);
    for (id, name) in themes {
        ctx.push_button(
            row.next_rect(144.0),
            &name,
            active == Some(id.as_str()),
            CenterAction::ApplyTheme(id),
        );
    }
    y = row.finish_y(10.0);

    let mut b_row = FlowRow::new(body.x, y, body.x + body.width, 32.0, 8.0, 8.0);
    ctx.push_button(
        b_row.next_rect(180.0),
        &cat.center.th_revert,
        false,
        CenterAction::RevertTheme,
    );
    ctx.push_button(
        b_row.next_rect(188.0),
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
        Rect::new(body.x, y, body.width, 22.0),
        &cat.center.th_pers_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    y += 28.0;
    let p = &state.config.themes.personalization;
    let w = body.width.min(400.0);
    ctx.push_button(
        Rect::new(body.x, y, w, 30.0),
        &cat.center.th_pers_enable,
        p.enabled,
        CenterAction::TogglePersonalizationEnabled,
    );
    y += 38.0;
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
    let mut al_row = FlowRow::new(body.x, y, body.x + body.width, 30.0, 8.0, 8.0);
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
        Rect::new(body.x, y, w, 30.0),
        &cat.center.th_taskbar_autohide,
        p.taskbar_auto_hide.unwrap_or(false),
        CenterAction::ToggleTaskbarAutoHide,
    );
    y += 36.0;
    ctx.push_button(
        Rect::new(body.x, y, w, 30.0),
        &cat.center.th_taskbar_transparency,
        p.taskbar_transparency.unwrap_or(true),
        CenterAction::ToggleTaskbarTransparency,
    );
    y += 36.0;
    let cur_sz = p.desktop_icon_size_px.unwrap_or(48);
    ctx.push_button(
        Rect::new(body.x, y, w, 30.0),
        &format!("{}: {cur_sz} px", cat.center.th_icon_size),
        p.desktop_icon_size_px.is_some(),
        CenterAction::CycleDesktopIconSize,
    );
}
