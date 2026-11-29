//! `Settings` view inside Control Center (language, theme, autostart, desktop, diagnostics).

use deskr_core::ThemeMode;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, Rect, rendered_contrast};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};

pub(crate) fn build_settings_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    let max_right = body.x + body.width;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(24.0)),
        &cat.center.language,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(28.0);
    let mut lang_row = FlowRow::new(body.x, y, max_right, ctx.row_h(32.0), 10.0, 8.0);
    ctx.push_button(
        lang_row.next_rect(140.0),
        &cat.center.locale_en,
        state.config.general.locale == "en",
        CenterAction::SetLocale("en".into()),
    );
    ctx.push_button(
        lang_row.next_rect(170.0),
        &cat.center.locale_ar,
        state.config.general.locale == "ar",
        CenterAction::SetLocale("ar".into()),
    );
    y = lang_row.finish_y(12.0);

    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(24.0)),
        &cat.center.theme,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(30.0);
    let themes = [
        (ThemeMode::System, &cat.center.theme_system),
        (ThemeMode::Light, &cat.center.theme_light),
        (ThemeMode::Dark, &cat.center.theme_dark),
        (ThemeMode::HighContrast, &cat.center.theme_hc),
    ];
    let mut theme_row = FlowRow::new(body.x, y, max_right, ctx.row_h(32.0), 8.0, 8.0);
    for (tm, lbl) in themes {
        ctx.push_button(
            theme_row.next_rect(116.0),
            lbl,
            state.config.appearance.theme_mode == tm,
            CenterAction::SetThemeMode(tm),
        );
    }
    y = theme_row.finish_y(14.0);

    y = draw_behavior_toggles(state, cat, body, y, ctx);
    draw_diagnostics_footer(state, cat, body, y, ctx);
}

fn draw_behavior_toggles(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let toggles = [
        (
            &cat.center.autostart,
            state.config.general.autostart,
            CenterAction::ToggleAutostart,
        ),
        (
            &cat.center.hide_desktop_icons,
            state.config.general.hide_desktop_icons,
            CenterAction::ToggleHideIcons,
        ),
        (
            &cat.center.unboxed_icons,
            state.config.general.unboxed_icons_stay_visible,
            CenterAction::ToggleUnboxedIcons,
        ),
        (
            &cat.center.cursor_fade,
            state.config.boxes.cursor_away_fade_enabled,
            CenterAction::ToggleCursorFade,
        ),
        (
            &cat.center.frosted_glass,
            state.config.appearance.frosted_glass_enabled,
            CenterAction::ToggleFrostedGlass,
        ),
        (
            &cat.center.double_click_toggle,
            state.config.boxes.double_click_desktop_toggles,
            CenterAction::ToggleDoubleClick,
        ),
    ];
    let btn_h = ctx.row_h(32.0);
    let step_y = btn_h + 6.0;
    for (label, enabled, action) in toggles {
        ctx.push_button(
            Rect::new(body.x, y, body.width.min(440.0), btn_h),
            label,
            enabled,
            action,
        );
        y += step_y;
    }
    y + 6.0
}

fn draw_diagnostics_footer(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) {
    let hk = format!(
        "{}: {} | {}: {}",
        cat.center.hotkey_toggle_boxes,
        state.config.hotkeys.toggle_boxes,
        cat.center.hotkey_open_center,
        state.config.hotkeys.open_control_center
    );
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &hk,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    y += ctx.line_h(30.0);
    let mut row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(34.0), 12.0, 8.0);
    ctx.push_button(
        row.next_rect(220.0),
        &cat.center.restore_defaults,
        false,
        CenterAction::RestoreDefaults,
    );
    ctx.push_button(
        row.next_rect(220.0),
        &cat.center.copy_diagnostics,
        false,
        CenterAction::CopyDiagnostics,
    );
    let banner_y = row.finish_y(8.0);
    if let Some(ref banner) = state.status_banner {
        let surf = Color::rgb(
            ctx.tokens.surface_bg.r,
            ctx.tokens.surface_bg.g,
            ctx.tokens.surface_bg.b,
        );
        let banner_fg = if rendered_contrast(ctx.tokens.accent, surf) >= 4.5 {
            ctx.tokens.accent
        } else {
            ctx.tokens.text_primary
        };
        ctx.push_text(
            Rect::new(body.x, banner_y, body.width, 22.0),
            banner,
            12.0,
            false,
            banner_fg,
        );
    }
}
