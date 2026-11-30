//! Digital, analog vector skins, and world-clock rendering for [`deskr_core::WidgetKind::Clock`].

use std::f32::consts::TAU;

use deskr_core::{CivilDate, ClockSkin, LocalWallTime, format_digits, world_clock_hm_from_unix};

use crate::geometry::{Point, Rect, mirror_rect};
use crate::scene::DrawOp;
use crate::text::TextAlign;
use crate::widget_scene::{WidgetDrawCtx, WidgetSceneInput};

pub(crate) fn draw_clock_body(input: &WidgetSceneInput<'_>, h: f32, ctx: &mut WidgetDrawCtx<'_>) {
    let clk = &input.instance.clock;
    let arabic_digits = clk.arabic_indic_digits;
    match clk.skin {
        ClockSkin::Digital => draw_digital_clock(input, h, arabic_digits, ctx),
        ClockSkin::AnalogMinimal => draw_analog_clock(input, h, false, arabic_digits, ctx),
        ClockSkin::AnalogClassic => draw_analog_clock(input, h, true, arabic_digits, ctx),
    }
}

fn format_wall_time(wt: LocalWallTime, use_24h: bool, show_seconds: bool, arabic: bool) -> String {
    let raw = if use_24h {
        if show_seconds {
            format!("{:02}:{:02}:{:02}", wt.hour, wt.minute, wt.second)
        } else {
            format!("{:02}:{:02}", wt.hour, wt.minute)
        }
    } else {
        let h12 = match wt.hour % 12 {
            0 => 12,
            v => v,
        };
        let suffix = if wt.hour < 12 { "AM" } else { "PM" };
        if show_seconds {
            format!("{h12:02}:{:02}:{:02} {suffix}", wt.minute, wt.second)
        } else {
            format!("{h12:02}:{:02} {suffix}", wt.minute)
        }
    };
    format_digits(&raw, arabic)
}

fn draw_digital_clock(
    input: &WidgetSceneInput<'_>,
    h: f32,
    arabic: bool,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let clk = &input.instance.clock;
    let time_str = format_wall_time(input.local_time, clk.use_24h, clk.show_seconds, arabic);
    ctx.push_text(
        Rect::new(12.0, 36.0, ctx.w - 24.0, 38.0),
        &time_str,
        28.0,
        true,
        ctx.tokens.text_primary,
        TextAlign::Leading,
    );

    let date = CivilDate::from_unix_secs(input.unix_secs);
    let date_raw = format!("{:04}-{:02}-{:02}", date.year, date.month, date.day);
    ctx.push_text(
        Rect::new(12.0, 78.0, ctx.w - 24.0, 20.0),
        &format_digits(&date_raw, arabic),
        12.0,
        false,
        ctx.safe_accent(),
        TextAlign::Leading,
    );

    draw_world_clocks_list(input, 104.0, h, 12.0, ctx.w - 24.0, arabic, ctx);
}

fn draw_analog_clock(
    input: &WidgetSceneInput<'_>,
    h: f32,
    classic_ticks: bool,
    arabic: bool,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let dial_box = mirror_rect(ctx.w, Rect::new(14.0, 38.0, 96.0, 96.0), ctx.dir);
    let center = Point::new(
        dial_box.x + dial_box.width * 0.5,
        dial_box.y + dial_box.height * 0.5,
    );
    let radius = 44.0_f32;
    ctx.scene.push(DrawOp::StrokeCircle {
        center,
        radius,
        stroke_width: 1.5,
        color: ctx.tokens.border_subtle,
    });

    draw_analog_dial_ticks(center, radius, classic_ticks, ctx);
    draw_analog_hands(
        center,
        radius,
        input.local_time,
        input.instance.clock.show_seconds,
        ctx,
    );

    let clk = &input.instance.clock;
    let compact_time = format_wall_time(input.local_time, clk.use_24h, false, arabic);
    ctx.push_text(
        Rect::new(120.0, 44.0, (ctx.w - 132.0).max(48.0), 26.0),
        &compact_time,
        18.0,
        true,
        ctx.tokens.text_primary,
        TextAlign::Leading,
    );
    draw_world_clocks_list(
        input,
        76.0,
        h,
        120.0,
        (ctx.w - 132.0).max(48.0),
        arabic,
        ctx,
    );
}

fn draw_analog_dial_ticks(
    center: Point,
    radius: f32,
    classic_ticks: bool,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let tick_step = if classic_ticks { 1 } else { 3 };
    for idx in (0..12).step_by(tick_step) {
        let angle = (idx as f32 / 12.0) * TAU - std::f32::consts::FRAC_PI_2;
        let (sin_a, cos_a) = angle.sin_cos();
        let inner = if idx % 3 == 0 {
            radius - 7.0
        } else {
            radius - 4.0
        };
        ctx.scene.push(DrawOp::DrawLine {
            p0: Point::new(center.x + cos_a * inner, center.y + sin_a * inner),
            p1: Point::new(
                center.x + cos_a * (radius - 1.5),
                center.y + sin_a * (radius - 1.5),
            ),
            stroke_width: if idx % 3 == 0 { 1.6 } else { 1.0 },
            color: ctx.tokens.text_secondary,
        });
    }
}

fn draw_analog_hands(
    center: Point,
    radius: f32,
    wt: LocalWallTime,
    show_seconds: bool,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let min_frac = (f32::from(wt.minute) + f32::from(wt.second) / 60.0) / 60.0;
    let hr_frac = (f32::from(wt.hour % 12) + min_frac) / 12.0;

    let (hr_s, hr_c) = (hr_frac * TAU - std::f32::consts::FRAC_PI_2).sin_cos();
    ctx.scene.push(DrawOp::DrawLine {
        p0: center,
        p1: Point::new(
            center.x + hr_c * (radius * 0.54),
            center.y + hr_s * (radius * 0.54),
        ),
        stroke_width: 2.8,
        color: ctx.tokens.text_primary,
    });

    let (mn_s, mn_c) = (min_frac * TAU - std::f32::consts::FRAC_PI_2).sin_cos();
    ctx.scene.push(DrawOp::DrawLine {
        p0: center,
        p1: Point::new(
            center.x + mn_c * (radius * 0.78),
            center.y + mn_s * (radius * 0.78),
        ),
        stroke_width: 2.0,
        color: ctx.tokens.text_primary,
    });

    if show_seconds {
        let sc_frac = f32::from(wt.second) / 60.0;
        let (sc_s, sc_c) = (sc_frac * TAU - std::f32::consts::FRAC_PI_2).sin_cos();
        let acc = ctx.safe_accent();
        ctx.scene.push(DrawOp::DrawLine {
            p0: center,
            p1: Point::new(
                center.x + sc_c * (radius * 0.84),
                center.y + sc_s * (radius * 0.84),
            ),
            stroke_width: 1.2,
            color: acc,
        });
    }
}

fn draw_world_clocks_list(
    input: &WidgetSceneInput<'_>,
    start_y: f32,
    max_h: f32,
    x: f32,
    w: f32,
    arabic: bool,
    ctx: &mut WidgetDrawCtx<'_>,
) {
    let mut y = start_y;
    for wc in input.instance.clock.world_clocks.iter().take(3) {
        if y + 18.0 > max_h - 6.0 {
            break;
        }
        let wt = world_clock_hm_from_unix(input.unix_secs, wc.utc_offset_mins);
        let t_str = format_digits(&format!("{:02}:{:02}", wt.hour, wt.minute), arabic);
        let row = format!("{}: {t_str}", wc.label);
        ctx.push_text(
            Rect::new(x, y, w, 18.0),
            &row,
            11.5,
            false,
            ctx.tokens.text_secondary,
            TextAlign::Leading,
        );
        y += 20.0;
    }
}
