//! `Settings` view inside Control Center (sectioned language, theme, desktop behavior, diagnostics).

use deskr_core::ThemeMode;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::draw_section_frame;

pub(crate) fn build_settings_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let y = draw_locale_and_theme_section(state, cat, body, body.y, ctx);
    let y = draw_behavior_toggles(state, cat, body, y, ctx);
    draw_diagnostics_footer(state, cat, body, y, ctx);
}

fn draw_locale_and_theme_section(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let inner_w = (body.width - 28.0).max(80.0);
    let mut cy = y + 10.0;
    ctx.push_text(
        Rect::new(inner_x, cy, inner_w, ctx.line_h(24.0)),
        &cat.center.language,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(28.0);
    let mut lang_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(32.0), 10.0, 8.0);
    ctx.push_button(
        lang_row.next_rect(140.0),
        &cat.center.locale_en,
        state.config.general.locale == "en",
        CenterAction::SetLocale("en".into()),
    );
    ctx.push_button(
        lang_row.next_rect(176.0),
        &cat.center.locale_ar,
        state.config.general.locale == "ar",
        CenterAction::SetLocale("ar".into()),
    );
    cy = lang_row.finish_y(12.0);

    ctx.push_text(
        Rect::new(inner_x, cy, inner_w, ctx.line_h(24.0)),
        &cat.center.theme,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(28.0);
    let mut theme_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(32.0), 8.0, 8.0);
    for (tm, lbl) in [
        (ThemeMode::System, &cat.center.theme_system),
        (ThemeMode::Light, &cat.center.theme_light),
        (ThemeMode::Dark, &cat.center.theme_dark),
        (ThemeMode::HighContrast, &cat.center.theme_hc),
    ] {
        ctx.push_button(
            theme_row.next_rect(116.0),
            lbl,
            state.config.appearance.theme_mode == tm,
            CenterAction::SetThemeMode(tm),
        );
    }
    let end_y = theme_row.finish_y(12.0);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
    end_y + 12.0
}

fn draw_behavior_toggles(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let btn_w = (body.width - 28.0).min(340.0);
    let mut grid = FlowRow::new(inner_x, y + 12.0, inner_r, ctx.row_h(32.0), 8.0, 8.0);
    for (label, enabled, action) in [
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
        (
            &cat.center.opt_in_updates,
            state.config.general.check_for_updates,
            CenterAction::ToggleCheckUpdatesOptIn,
        ),
    ] {
        ctx.push_button(grid.next_rect(btn_w), label, enabled, action);
    }
    let end_y = grid.finish_y(12.0);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
    end_y + 12.0
}

fn draw_diagnostics_footer(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let inner_w = (body.width - 28.0).max(80.0);
    let mut cy = y + 10.0;
    let hk = format!(
        "{}: {} | {}: {}",
        cat.center.hotkey_toggle_boxes,
        state.config.hotkeys.toggle_boxes,
        cat.center.hotkey_open_center,
        state.config.hotkeys.open_control_center
    );
    ctx.push_text(
        Rect::new(inner_x, cy, inner_w, ctx.line_h(22.0)),
        &hk,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    cy += ctx.line_h(28.0);
    let mut row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(34.0), 10.0, 8.0);
    ctx.push_button(
        row.next_rect(210.0),
        &cat.center.restore_defaults,
        false,
        CenterAction::RestoreDefaults,
    );
    ctx.push_button(
        row.next_rect(210.0),
        &cat.center.copy_diagnostics,
        false,
        CenterAction::CopyDiagnostics,
    );
    ctx.push_button(
        row.next_rect(210.0),
        &cat.center.check_updates_btn,
        false,
        CenterAction::CheckForUpdates,
    );
    let mut end_y = row.finish_y(10.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(inner_x, end_y, inner_w, ctx.line_h(22.0)), banner);
        end_y += ctx.line_h(26.0);
    }
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
}

pub(crate) fn run_opt_in_update_check(
    state: &mut CenterState,
    bridge: &mut dyn crate::bridge::CenterPlatformBridge,
) -> Result<(), crate::CenterError> {
    let cat = state.catalog();
    let outcome = bridge.check_for_updates(
        state.config.general.check_for_updates,
        env!("CARGO_PKG_VERSION"),
    )?;
    state.status_banner = Some(match outcome {
        deskr_platform::VerifiedUpdateOutcome::ManagedByStore => {
            "Updates are managed automatically by Microsoft Store.".to_owned()
        }
        deskr_platform::VerifiedUpdateOutcome::OptInDisabled => cat.center.updates_opt_in_disabled,
        deskr_platform::VerifiedUpdateOutcome::UpToDate { current_version } => {
            format!("{} ({current_version})", cat.center.updates_up_to_date)
        }
        deskr_platform::VerifiedUpdateOutcome::UpdateAvailable { version, tag, .. } => {
            format!("{} {version} ({tag})", cat.center.updates_available_prefix)
        }
    });
    Ok(())
}
