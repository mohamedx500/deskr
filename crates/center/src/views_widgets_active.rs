//! Active widget instance selector, live preview card, and per-kind controls (`M3`).

use deskr_core::{ClockSkin, PomodoroPhase, WidgetInstance, WidgetKind, world_clock_hm_from_unix};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::draw_section_frame;

fn selected_widget(state: &CenterState) -> Option<&WidgetInstance> {
    state
        .selected_widget_id
        .and_then(|id| state.config.widgets.instances.iter().find(|w| w.id == id))
        .or_else(|| state.config.widgets.instances.first())
}

pub(crate) fn draw_active_widgets_section(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) {
    if state.config.widgets.instances.is_empty() {
        return;
    }
    let inner_x = body.x + 14.0;
    let inner_r = body.right() - 14.0;
    let inner_w = (body.width - 28.0).max(80.0);
    let mut cy = y + 10.0;
    ctx.push_text(
        Rect::new(inner_x, cy, inner_w, ctx.line_h(22.0)),
        &cat.widgets.active_heading,
        13.5,
        true,
        ctx.tokens.text_primary,
    );
    cy += ctx.line_h(26.0);
    cy = draw_instance_selector(state, cat, inner_x, cy, inner_r, ctx);
    if let Some(inst) = selected_widget(state) {
        cy = draw_live_widget_preview(state, inst, cat, inner_x, cy, inner_w, ctx);
        cy = draw_selected_widget_controls(state, inst, cat, inner_x, cy, inner_r, ctx);
    }
    draw_section_frame(ctx, Rect::new(body.x, y, body.width, cy - y + 6.0));
}

fn draw_instance_selector(
    state: &CenterState,
    cat: &LocaleCatalog,
    x: f32,
    y: f32,
    max_r: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let active_id = selected_widget(state).map(|w| w.id);
    let mut row = FlowRow::new(x, y, max_r, ctx.row_h(30.0), 8.0, 8.0);
    for inst in &state.config.widgets.instances {
        let kind_name = match inst.kind {
            WidgetKind::Clock => &cat.widgets.clock_title,
            WidgetKind::DateCalendar => &cat.widgets.calendar_title,
            WidgetKind::Notes => &cat.widgets.notes_title,
            WidgetKind::Pomodoro => &cat.widgets.pomodoro_title,
        };
        ctx.push_button(
            row.next_rect(140.0),
            &format!("{kind_name} #{}", inst.id.0),
            active_id == Some(inst.id),
            CenterAction::SelectWidget(inst.id),
        );
    }
    row.finish_y(10.0)
}

fn draw_live_widget_preview(
    state: &CenterState,
    inst: &WidgetInstance,
    cat: &LocaleCatalog,
    x: f32,
    y: f32,
    w: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let card_h = (ctx.line_h(24.0) + ctx.line_h(20.0) + 28.0).max(78.0);
    let card_logical = Rect::new(x, y, w.min(360.0), card_h);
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

    let summary = preview_summary_lines(state, inst, cat);
    let text_w = (card_logical.width - 84.0).max(60.0);
    let l1_h = ctx.line_h(24.0);
    ctx.push_text(
        Rect::new(x + 14.0, y + 10.0, text_w, l1_h),
        &summary.0,
        14.5,
        true,
        ctx.tokens.text_primary,
    );
    ctx.push_text(
        Rect::new(x + 14.0, y + 14.0 + l1_h, text_w, ctx.line_h(20.0)),
        &summary.1,
        12.0,
        false,
        ctx.tokens.text_secondary,
    );
    if matches!(inst.kind, WidgetKind::Clock | WidgetKind::Pomodoro) {
        draw_widget_preview_dial(x + card_logical.width - 58.0, y + 14.0, ctx);
    }
    y + card_h + 10.0
}

fn draw_widget_preview_dial(logical_x: f32, logical_y: f32, ctx: &mut UiCtx<'_>) {
    let dial = mirror_rect(
        ctx.container_w,
        Rect::new(logical_x, logical_y, 44.0, 44.0),
        ctx.dir,
    );
    let center = Point::new(dial.x + 22.0, dial.y + 22.0);
    ctx.scene.push(DrawOp::StrokeCircle {
        center,
        radius: 18.0,
        stroke_width: 2.0,
        color: ctx.tokens.accent,
    });
    ctx.scene.push(DrawOp::DrawLine {
        p0: center,
        p1: Point::new(center.x, center.y - 11.0),
        stroke_width: 2.0,
        color: ctx.tokens.text_primary,
    });
}

fn preview_summary_lines(
    state: &CenterState,
    inst: &WidgetInstance,
    cat: &LocaleCatalog,
) -> (String, String) {
    match inst.kind {
        WidgetKind::Clock => {
            let wt = world_clock_hm_from_unix(1_795_915_800, 120);
            let skin = match inst.clock.skin {
                ClockSkin::Digital => &cat.widgets.skin_digital,
                ClockSkin::AnalogMinimal => &cat.widgets.skin_analog_min,
                ClockSkin::AnalogClassic => &cat.widgets.skin_analog_classic,
            };
            (
                format!("{:02}:{:02}  ({skin})", wt.hour, wt.minute),
                format!("{} world clocks", inst.clock.world_clocks.len()),
            )
        }
        WidgetKind::DateCalendar => {
            let n = inst.calendar.agenda_events.len();
            let sub = if n == 0 {
                cat.widgets.empty_agenda.clone()
            } else {
                format!("{n} .ics events")
            };
            (cat.widgets.calendar_title.clone(), sub)
        }
        WidgetKind::Notes => {
            let first = inst.notes.body.lines().next().unwrap_or("");
            (inst.notes.title.clone(), first.to_owned())
        }
        WidgetKind::Pomodoro => {
            let running = state
                .widget_status
                .as_ref()
                .is_some_and(|ws| ws.running_pomodoros.contains(&inst.id));
            let (mins, secs) = (
                inst.pomodoro.remaining_secs / 60,
                inst.pomodoro.remaining_secs % 60,
            );
            let ph = match inst.pomodoro.phase {
                PomodoroPhase::Focus => &cat.widgets.pomo_focus,
                PomodoroPhase::ShortBreak => &cat.widgets.pomo_break,
            };
            let run_tag = if running {
                &cat.widgets.pomo_pause
            } else {
                &cat.widgets.pomo_start
            };
            (
                format!("{mins:02}:{secs:02} - {ph}"),
                format!("#{} ({run_tag})", inst.pomodoro.completed_sessions),
            )
        }
    }
}

fn draw_selected_widget_controls(
    state: &CenterState,
    inst: &WidgetInstance,
    cat: &LocaleCatalog,
    x: f32,
    y: f32,
    max_r: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut base = FlowRow::new(x, y, max_r, ctx.row_h(30.0), 8.0, 8.0);
    let pin_lbl = if inst.pinned {
        &cat.widgets.pinned_label
    } else {
        &cat.widgets.unpinned_label
    };
    ctx.push_button(
        base.next_rect(112.0),
        pin_lbl,
        inst.pinned,
        CenterAction::ToggleWidgetPinned(inst.id),
    );
    ctx.push_button(
        base.next_rect(160.0),
        &format!("{}: {:.0}%", cat.center.opacity, inst.opacity * 100.0),
        false,
        CenterAction::CycleWidgetOpacity(inst.id),
    );
    ctx.push_button(
        base.next_rect(144.0),
        &cat.widgets.remove_widget,
        false,
        CenterAction::RemoveWidget(inst.id),
    );
    let ny = base.finish_y(8.0);
    draw_widget_kind_controls(state, inst, cat, x, ny, max_r, ctx)
}

fn draw_widget_kind_controls(
    state: &CenterState,
    inst: &WidgetInstance,
    cat: &LocaleCatalog,
    x: f32,
    ny: f32,
    max_r: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut kind_row = FlowRow::new(x, ny, max_r, ctx.row_h(30.0), 8.0, 8.0);
    match inst.kind {
        WidgetKind::Clock => draw_clock_controls(inst, cat, &mut kind_row, ctx),
        WidgetKind::DateCalendar => {
            ctx.push_button(
                kind_row.next_rect(168.0),
                &cat.widgets.import_ics,
                false,
                CenterAction::ImportWidgetIcs(inst.id),
            );
        }
        WidgetKind::Notes => {
            ctx.push_button(
                kind_row.next_rect(176.0),
                &cat.widgets.notes_preset_cycle,
                false,
                CenterAction::CycleWidgetNotePreset(inst.id),
            );
            ctx.push_button(
                kind_row.next_rect(132.0),
                &cat.widgets.notes_clear,
                false,
                CenterAction::ClearWidgetNote(inst.id),
            );
        }
        WidgetKind::Pomodoro => draw_pomodoro_controls(state, inst, cat, &mut kind_row, ctx),
    }
    kind_row.finish_y(6.0)
}

fn draw_clock_controls(
    inst: &WidgetInstance,
    cat: &LocaleCatalog,
    row: &mut FlowRow,
    ctx: &mut UiCtx<'_>,
) {
    for (skin, lbl) in [
        (ClockSkin::Digital, &cat.widgets.skin_digital),
        (ClockSkin::AnalogMinimal, &cat.widgets.skin_analog_min),
        (ClockSkin::AnalogClassic, &cat.widgets.skin_analog_classic),
    ] {
        ctx.push_button(
            row.next_rect(140.0),
            lbl,
            inst.clock.skin == skin,
            CenterAction::SetClockSkin(inst.id, skin),
        );
    }
    ctx.push_button(
        row.next_rect(144.0),
        &cat.widgets.clock_24h,
        inst.clock.use_24h,
        CenterAction::ToggleClock24h(inst.id),
    );
    ctx.push_button(
        row.next_rect(144.0),
        &cat.widgets.clock_seconds,
        inst.clock.show_seconds,
        CenterAction::ToggleClockSeconds(inst.id),
    );
    ctx.push_button(
        row.next_rect(164.0),
        &cat.widgets.clock_arabic_digits,
        inst.clock.arabic_indic_digits,
        CenterAction::ToggleClockArabicDigits(inst.id),
    );
}

fn draw_pomodoro_controls(
    state: &CenterState,
    inst: &WidgetInstance,
    cat: &LocaleCatalog,
    row: &mut FlowRow,
    ctx: &mut UiCtx<'_>,
) {
    let running = state
        .widget_status
        .as_ref()
        .is_some_and(|ws| ws.running_pomodoros.contains(&inst.id));
    let toggle_lbl = if running {
        &cat.widgets.pomo_pause
    } else {
        &cat.widgets.pomo_start
    };
    ctx.push_button(
        row.next_rect(112.0),
        toggle_lbl,
        running,
        CenterAction::PomodoroControl(inst.id, deskr_ipc::PomodoroIpcAction::ToggleRun),
    );
    ctx.push_button(
        row.next_rect(112.0),
        &cat.widgets.pomo_reset,
        false,
        CenterAction::PomodoroControl(inst.id, deskr_ipc::PomodoroIpcAction::Reset),
    );
    ctx.push_button(
        row.next_rect(112.0),
        &cat.widgets.pomo_skip,
        false,
        CenterAction::PomodoroControl(inst.id, deskr_ipc::PomodoroIpcAction::SkipPhase),
    );
    ctx.push_button(
        row.next_rect(188.0),
        &cat.widgets.pomo_duration_cycle,
        inst.pomodoro.focus_mins == 50,
        CenterAction::CyclePomodoroDuration(inst.id),
    );
}
