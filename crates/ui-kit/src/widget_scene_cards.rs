//! Scene builders for `DateCalendar`, `Notes`, and `Pomodoro` core widgets (`M3`).

use std::f32::consts::TAU;

use deskr_core::{CivilDate, PomodoroPhase};

use crate::geometry::{Point, Rect, mirror_rect};
use crate::scene::DrawOp;
use crate::text::TextAlign;
use crate::widget_scene::{WidgetDrawCtx, WidgetHitAction, WidgetHitRegion, WidgetSceneInput};

pub(crate) fn draw_calendar_body(
    input: &WidgetSceneInput<'_>,
    h: f32,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let today = CivilDate::from_unix_secs(input.unix_secs);
    let badge = mirror_rect(ctx.w, Rect::new(12.0, 36.0, 48.0, 44.0), ctx.dir);
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: badge,
        radius: ctx.tokens.radii.md,
        color: ctx.tokens.card_bg,
    });
    let acc = ctx.safe_accent();
    ctx.push_text(
        Rect::new(12.0, 42.0, 48.0, 30.0),
        &format!("{:02}", today.day),
        20.0,
        true,
        acc,
        TextAlign::Center,
    );
    ctx.push_text(
        Rect::new(68.0, 44.0, (ctx.w - 80.0).max(48.0), 22.0),
        &format!("{:04}-{:02}-{:02}", today.year, today.month, today.day),
        14.0,
        true,
        ctx.tokens.text_primary,
        TextAlign::Leading,
    );

    draw_calendar_agenda(input, today.ymd_key(), h, ctx);
    ctx.push_pill_btn(
        Rect::new(12.0, h - 34.0, 112.0, 24.0),
        input.labels.import_ics,
        false,
        WidgetHitAction::ImportIcs,
    );
}

fn draw_calendar_agenda(
    input: &WidgetSceneInput<'_>,
    today_key: u32,
    h: f32,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let upcoming: Vec<_> = input
        .instance
        .calendar
        .agenda_events
        .iter()
        .filter(|e| e.date_ymd >= today_key)
        .take(3)
        .collect();
    if upcoming.is_empty() {
        ctx.push_text(
            Rect::new(12.0, 92.0, ctx.w - 24.0, 20.0),
            input.labels.empty_agenda,
            12.0,
            false,
            ctx.tokens.text_secondary,
            TextAlign::Leading,
        );
        return;
    }
    let mut y = 86.0;
    for ev in upcoming {
        if y + 20.0 > h - 38.0 {
            break;
        }
        let line = format!("{}  {}", ev.display_when(), ev.summary);
        ctx.push_text(
            Rect::new(12.0, y, ctx.w - 24.0, 18.0),
            &line,
            11.5,
            false,
            ctx.tokens.text_primary,
            TextAlign::Leading,
        );
        y += 22.0;
    }
}

pub(crate) fn draw_notes_body(input: &WidgetSceneInput<'_>, h: f32, ctx: &mut WidgetDrawCtx<'_>) {
    let lines: Vec<&str> = input.instance.notes.body.split('\n').collect();
    let max_rows = ((h - 44.0) / 20.0).floor().max(1.0) as usize;
    let total = lines.len().max(1);
    let mut y = 38.0;
    for (idx, raw_line) in lines.iter().take(max_rows).enumerate() {
        let is_last_shown = idx + 1 == total.min(max_rows);
        let text = if input.notes_focused && is_last_shown {
            format!("{raw_line}|")
        } else {
            (*raw_line).to_owned()
        };
        ctx.push_text(
            Rect::new(12.0, y, ctx.w - 24.0, 18.0),
            &text,
            12.0,
            false,
            ctx.tokens.text_primary,
            TextAlign::Leading,
        );
        y += 20.0;
    }

    let body_hit = mirror_rect(
        ctx.w,
        Rect::new(8.0, 34.0, ctx.w - 16.0, (h - 42.0).max(32.0)),
        ctx.dir,
    );
    ctx.hits.push(WidgetHitRegion {
        rect: body_hit,
        action: WidgetHitAction::FocusNotes,
    });
}

pub(crate) fn draw_pomodoro_body(
    input: &WidgetSceneInput<'_>,
    h: f32,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let pomo = &input.instance.pomodoro;
    let total_secs = match pomo.phase {
        PomodoroPhase::Focus => u32::from(pomo.focus_mins.max(1)) * 60,
        PomodoroPhase::ShortBreak => u32::from(pomo.break_mins.max(1)) * 60,
    };
    let rem = pomo.remaining_secs.min(total_secs);
    let progress = (rem as f32 / total_secs.max(1) as f32).clamp(0.0, 1.0);

    let ring_box = mirror_rect(ctx.w, Rect::new(16.0, 38.0, 88.0, 88.0), ctx.dir);
    let center = Point::new(ring_box.x + 44.0, ring_box.y + 44.0);
    draw_progress_arc(center, 38.0, progress, ctx);

    let mins = rem / 60;
    let secs = rem % 60;
    ctx.push_text(
        Rect::new(16.0, 68.0, 88.0, 24.0),
        &format!("{mins:02}:{secs:02}"),
        15.0,
        true,
        ctx.tokens.text_primary,
        TextAlign::Center,
    );

    let phase_lbl = match pomo.phase {
        PomodoroPhase::Focus => input.labels.pomo_focus,
        PomodoroPhase::ShortBreak => input.labels.pomo_break,
    };
    let acc = ctx.safe_accent();
    ctx.push_text(
        Rect::new(116.0, 48.0, (ctx.w - 128.0).max(48.0), 22.0),
        phase_lbl,
        14.0,
        true,
        acc,
        TextAlign::Leading,
    );
    ctx.push_text(
        Rect::new(116.0, 74.0, (ctx.w - 128.0).max(48.0), 20.0),
        &format!("#{}", pomo.completed_sessions),
        12.0,
        false,
        ctx.tokens.text_secondary,
        TextAlign::Leading,
    );

    draw_pomodoro_buttons(input, h, ctx);
}

fn draw_pomodoro_buttons(input: &WidgetSceneInput<'_>, h: f32, ctx: &mut WidgetDrawCtx<'_>) {
    let btn_y = h - 34.0;
    let btn_w = ((ctx.w - 36.0) / 3.0).floor().max(48.0);
    let run_lbl = if input.pomodoro_running {
        input.labels.pomo_pause
    } else {
        input.labels.pomo_start
    };
    ctx.push_pill_btn(
        Rect::new(12.0, btn_y, btn_w, 24.0),
        run_lbl,
        input.pomodoro_running,
        WidgetHitAction::PomodoroToggleRun,
    );
    ctx.push_pill_btn(
        Rect::new(18.0 + btn_w, btn_y, btn_w, 24.0),
        input.labels.pomo_reset,
        false,
        WidgetHitAction::PomodoroReset,
    );
    ctx.push_pill_btn(
        Rect::new(24.0 + btn_w * 2.0, btn_y, btn_w, 24.0),
        input.labels.pomo_skip,
        false,
        WidgetHitAction::PomodoroSkip,
    );
}

fn draw_progress_arc(center: Point, radius: f32, progress: f32, ctx: &mut WidgetDrawCtx<'_>) {
    ctx.scene.push(DrawOp::StrokeCircle {
        center,
        radius,
        stroke_width: 3.5,
        color: ctx.tokens.border_subtle,
    });
    let segments = 24usize;
    let active_segs = ((progress * segments as f32).round() as usize).min(segments);
    let acc = ctx.safe_accent();
    for i in 0..active_segs {
        let a0 = (i as f32 / segments as f32) * TAU - std::f32::consts::FRAC_PI_2;
        let a1 = ((i + 1) as f32 / segments as f32) * TAU - std::f32::consts::FRAC_PI_2;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        ctx.scene.push(DrawOp::DrawLine {
            p0: Point::new(center.x + c0 * radius, center.y + s0 * radius),
            p1: Point::new(center.x + c1 * radius, center.y + s1 * radius),
            stroke_width: 3.5,
            color: acc,
        });
    }
}
