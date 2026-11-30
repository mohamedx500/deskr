//! Wallpaper mode, display fit, slideshow schedule, and auto-pause section builders.

use deskr_core::{SlideshowSchedule, WallpaperMode, WallpaperPosition};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::Rect;

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::draw_section_frame;

pub(crate) fn draw_mode_fit_and_schedule(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let mut cy = y + 10.0;
    let mut mode_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(32.0), 8.0, 8.0);
    for (mode, lbl) in [
        (WallpaperMode::Disabled, &cat.center.wp_mode_off),
        (WallpaperMode::StaticPerMonitor, &cat.center.wp_mode_static),
        (WallpaperMode::Slideshow, &cat.center.wp_mode_slideshow),
        (WallpaperMode::DayNight, &cat.center.wp_mode_day_night),
    ] {
        ctx.push_button(
            mode_row.next_rect(116.0),
            lbl,
            state.config.wallpaper.mode == mode,
            CenterAction::SetWallpaperMode(mode),
        );
    }
    cy = mode_row.finish_y(10.0);
    let end_y = draw_fit_and_schedule_rows(state, cat, body, inner_x, cy, inner_r, ctx);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
    end_y + 12.0
}

fn draw_fit_and_schedule_rows(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    inner_x: f32,
    mut cy: f32,
    inner_r: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(inner_x, cy, (body.width - 28.0).max(80.0), ctx.line_h(20.0)),
        &cat.center.wp_fit,
        13.0,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(24.0);
    let mut fit_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(30.0), 8.0, 8.0);
    for (fit, lbl) in [
        (WallpaperPosition::Fill, &cat.center.wp_fit_fill),
        (WallpaperPosition::Fit, &cat.center.wp_fit_fit),
        (WallpaperPosition::Stretch, &cat.center.wp_fit_stretch),
        (WallpaperPosition::Tile, &cat.center.wp_fit_tile),
        (WallpaperPosition::Center, &cat.center.wp_fit_center),
        (WallpaperPosition::Span, &cat.center.wp_fit_span),
    ] {
        ctx.push_button(
            fit_row.next_rect(82.0),
            lbl,
            state.config.wallpaper.fit == fit,
            CenterAction::SetWallpaperFit(fit),
        );
    }
    cy = fit_row.finish_y(10.0);
    let sched_lbl = match state.config.wallpaper.schedule {
        SlideshowSchedule::IntervalSecs(_) => &cat.center.wp_sched_interval,
        SlideshowSchedule::TimeOfDayHours(_) => &cat.center.wp_sched_tod,
        SlideshowSchedule::OnLogin => &cat.center.wp_sched_login,
    };
    let mut act_row = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(30.0), 8.0, 8.0);
    ctx.push_button(
        act_row.next_rect(188.0),
        &format!("{}: {sched_lbl}", cat.center.wp_schedule),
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
        act_row.next_rect(148.0),
        &cat.center.wp_next_slide,
        false,
        CenterAction::NextWallpaperSlide,
    );
    act_row.finish_y(12.0)
}

pub(crate) fn draw_autopause_toggles(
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
        &cat.center.wp_autopause_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(26.0);
    let ap = &state.config.wallpaper.auto_pause;
    let mut grid = FlowRow::new(inner_x, cy, inner_r, ctx.row_h(30.0), 8.0, 8.0);
    let btn_w = (body.width - 28.0).min(340.0);
    for (label, enabled, action) in [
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
    ] {
        ctx.push_button(grid.next_rect(btn_w), label, enabled, action);
    }
    let end_y = grid.finish_y(12.0);
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, end_y - y));
}
