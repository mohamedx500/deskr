//! `Wallpapers` view inside Control Center (modes, fit, schedules, and auto-pause rules).

use deskr_core::{SlideshowSchedule, WallpaperMode, WallpaperPosition};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};

pub(crate) fn build_wallpapers_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(26.0)),
        &cat.center.wallpapers_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(32.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(22.0)), banner);
        y += ctx.line_h(26.0);
    }
    y = draw_mode_and_status(state, cat, body, y, ctx);
    y = draw_fit_row(state, cat, body, y, ctx);
    y = draw_schedule_row(state, cat, body, y, ctx);
    draw_autopause_toggles(state, cat, body, y, ctx);
}

fn draw_mode_and_status(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let modes = [
        (WallpaperMode::Disabled, &cat.center.wp_mode_off),
        (WallpaperMode::StaticPerMonitor, &cat.center.wp_mode_static),
        (WallpaperMode::Slideshow, &cat.center.wp_mode_slideshow),
        (WallpaperMode::DayNight, &cat.center.wp_mode_day_night),
    ];
    let mut row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(32.0), 8.0, 8.0);
    for (mode, lbl) in modes {
        ctx.push_button(
            row.next_rect(120.0),
            lbl,
            state.config.wallpaper.mode == mode,
            CenterAction::SetWallpaperMode(mode),
        );
    }
    y = row.finish_y(8.0);

    let count = state
        .wallpaper_status
        .as_ref()
        .map_or(state.config.wallpaper.imported_images.len(), |s| {
            s.candidate_count
        });
    let st_lbl = match state
        .wallpaper_status
        .as_ref()
        .and_then(|s| s.paused_reason.as_deref())
    {
        Some(reason) => format!("{} ({reason})", cat.center.wp_status_paused),
        None => cat.center.wp_status_active.clone(),
    };
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &format!("{}: {} | {}", cat.center.wp_candidates, count, st_lbl),
        12.0,
        false,
        ctx.tokens.text_secondary,
    );
    y += ctx.line_h(22.0);
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(20.0)),
        &cat.center.wp_drop_hint,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    y + ctx.line_h(26.0)
}

fn draw_fit_row(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.center.wp_fit,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(26.0);
    let fits = [
        (WallpaperPosition::Fill, &cat.center.wp_fit_fill),
        (WallpaperPosition::Fit, &cat.center.wp_fit_fit),
        (WallpaperPosition::Stretch, &cat.center.wp_fit_stretch),
        (WallpaperPosition::Tile, &cat.center.wp_fit_tile),
        (WallpaperPosition::Center, &cat.center.wp_fit_center),
        (WallpaperPosition::Span, &cat.center.wp_fit_span),
    ];
    let mut fit_row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(30.0), 8.0, 8.0);
    for (fit, lbl) in fits {
        ctx.push_button(
            fit_row.next_rect(86.0),
            lbl,
            state.config.wallpaper.fit == fit,
            CenterAction::SetWallpaperFit(fit),
        );
    }
    fit_row.finish_y(10.0)
}

fn draw_schedule_row(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let sched_lbl = match state.config.wallpaper.schedule {
        SlideshowSchedule::IntervalSecs(_) => &cat.center.wp_sched_interval,
        SlideshowSchedule::TimeOfDayHours(_) => &cat.center.wp_sched_tod,
        SlideshowSchedule::OnLogin => &cat.center.wp_sched_login,
    };
    let mut act_row = FlowRow::new(body.x, y, body.x + body.width, ctx.row_h(32.0), 8.0, 8.0);
    ctx.push_button(
        act_row.next_rect(196.0),
        &format!("{}: {}", cat.center.wp_schedule, sched_lbl),
        false,
        CenterAction::CycleWallpaperSchedule,
    );
    ctx.push_button(
        act_row.next_rect(144.0),
        &cat.center.wp_shuffle,
        state.config.wallpaper.shuffle,
        CenterAction::ToggleWallpaperShuffle,
    );
    ctx.push_button(
        act_row.next_rect(152.0),
        &cat.center.wp_next_slide,
        false,
        CenterAction::NextWallpaperSlide,
    );
    ctx.push_button(
        act_row.next_rect(176.0),
        &cat.center.wp_import_pictures,
        false,
        CenterAction::ImportPicturesFolder,
    );
    ctx.push_button(
        act_row.next_rect(176.0),
        &cat.center.wp_pick_files,
        false,
        CenterAction::PickWallpaperPaths,
    );
    act_row.finish_y(12.0)
}

fn draw_autopause_toggles(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.center.wp_autopause_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(28.0);
    let ap = &state.config.wallpaper.auto_pause;
    let toggles = [
        (
            &cat.center.wp_pause_fullscreen,
            ap.pause_on_fullscreen,
            CenterAction::TogglePauseFullscreen,
        ),
        (
            &cat.center.wp_pause_covered,
            ap.pause_on_covered_desktop,
            CenterAction::TogglePauseCovered,
        ),
        (
            &cat.center.wp_pause_battery,
            ap.pause_on_battery_saver,
            CenterAction::TogglePauseBattery,
        ),
        (
            &cat.center.wp_pause_locked,
            ap.pause_on_screen_off_or_locked,
            CenterAction::TogglePauseLocked,
        ),
        (
            &cat.center.wp_pause_remote,
            ap.pause_on_remote_session,
            CenterAction::TogglePauseRemote,
        ),
        (
            &cat.center.wp_pause_idle,
            ap.pause_on_user_idle,
            CenterAction::TogglePauseIdle,
        ),
    ];
    let w = body.width.min(400.0);
    let btn_h = ctx.row_h(30.0);
    let step_y = btn_h + 6.0;
    for (label, enabled, action) in toggles {
        ctx.push_button(Rect::new(body.x, y, w, btn_h), label, enabled, action);
        y += step_y;
    }
}
