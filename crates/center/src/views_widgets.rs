//! Control Center `Widgets` tab view (`M3`: visual catalog preview + active widget controls).

use deskr_core::WidgetKind;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::{GalleryCardSpec, draw_gallery_card, gallery_card_height};
use crate::views_widgets_active::draw_active_widgets_section;

pub(crate) fn build_widgets_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(26.0)),
        &cat.widgets.heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(32.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(20.0)), banner);
        y += ctx.line_h(24.0);
    }
    y = draw_master_row(state, cat, body, y, ctx);
    y = draw_widget_catalog(state, cat, body, y, ctx);
    draw_active_widgets_section(state, cat, body, y, ctx);
}

fn draw_master_row(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut row = FlowRow::new(body.x, y, body.right(), ctx.row_h(32.0), 8.0, 8.0);
    ctx.push_button(
        row.next_rect(196.0),
        &cat.widgets.enable_host,
        state.config.widgets.enabled,
        CenterAction::ToggleWidgetsEnabled,
    );
    ctx.push_button(
        row.next_rect(188.0),
        &cat.widgets.seed_four,
        false,
        CenterAction::SeedDefaultWidgets,
    );
    row.finish_y(14.0)
}

fn draw_widget_catalog(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.widgets.catalog_heading,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(28.0);

    let thumb_h = 52.0;
    let card_h = gallery_card_height(ctx, thumb_h);
    let mut grid = FlowRow::new(body.x, y, body.right(), card_h, 10.0, 10.0);
    for (kind, add_lbl, desc) in catalog_items(cat) {
        let is_active = state
            .config
            .widgets
            .instances
            .iter()
            .any(|w| w.kind == kind);
        draw_gallery_card(
            ctx,
            grid.next_rect(194.0),
            GalleryCardSpec {
                thumb_h,
                meta_text: desc,
                button_label: add_lbl,
                is_previewed: state.preview_widget_kind == kind,
                is_active,
                action: CenterAction::AddWidget(kind),
            },
            |c, tr| draw_catalog_widget_thumb(kind, tr, c),
        );
    }
    grid.finish_y(16.0)
}

fn catalog_items(cat: &LocaleCatalog) -> [(WidgetKind, &str, &str); 4] {
    [
        (
            WidgetKind::Clock,
            &cat.widgets.add_clock,
            &cat.widgets.clock_desc,
        ),
        (
            WidgetKind::DateCalendar,
            &cat.widgets.add_calendar,
            &cat.widgets.calendar_desc,
        ),
        (
            WidgetKind::Notes,
            &cat.widgets.add_notes,
            &cat.widgets.notes_desc,
        ),
        (
            WidgetKind::Pomodoro,
            &cat.widgets.add_pomodoro,
            &cat.widgets.pomodoro_desc,
        ),
    ]
}

fn draw_catalog_widget_thumb(kind: WidgetKind, logical: Rect, ctx: &mut UiCtx<'_>) {
    let r = mirror_rect(ctx.container_w, logical, ctx.dir);
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: r,
        radius: ctx.tokens.radii.sm,
        color: Color::rgb(24, 28, 36),
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: r,
        radius: ctx.tokens.radii.sm,
        stroke_width: 1.0,
        color: ctx.tokens.border_subtle,
    });
    let center = Point::new(r.x + r.width * 0.5, r.y + r.height * 0.5);
    draw_catalog_widget_glyph(kind, center, Color::rgb(241, 245, 249), ctx);
}

fn draw_catalog_widget_glyph(kind: WidgetKind, center: Point, fg: Color, ctx: &mut UiCtx<'_>) {
    match kind {
        WidgetKind::Clock | WidgetKind::Pomodoro => {
            draw_catalog_clock_or_pomo(kind, center, fg, ctx);
        }
        WidgetKind::DateCalendar => {
            let cal = Rect::new(center.x - 22.0, center.y - 15.0, 44.0, 30.0);
            ctx.scene.push(DrawOp::StrokeRoundedRect {
                rect: cal,
                radius: 4.0,
                stroke_width: 1.5,
                color: fg,
            });
            ctx.scene.push(DrawOp::DrawLine {
                p0: Point::new(cal.x + 4.0, cal.y + 8.0),
                p1: Point::new(cal.right() - 4.0, cal.y + 8.0),
                stroke_width: 2.0,
                color: ctx.tokens.accent,
            });
        }
        WidgetKind::Notes => {
            for dy in [-8.0f32, 0.0, 8.0] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0: Point::new(center.x - 24.0, center.y + dy),
                    p1: Point::new(center.x + if dy > 4.0 { 10.0 } else { 24.0 }, center.y + dy),
                    stroke_width: 1.8,
                    color: if dy < -4.0 { ctx.tokens.accent } else { fg },
                });
            }
        }
    }
}

fn draw_catalog_clock_or_pomo(kind: WidgetKind, center: Point, fg: Color, ctx: &mut UiCtx<'_>) {
    if kind == WidgetKind::Clock {
        ctx.scene.push(DrawOp::StrokeCircle {
            center,
            radius: 16.0,
            stroke_width: 1.8,
            color: ctx.tokens.accent,
        });
        for end in [
            Point::new(center.x, center.y - 10.0),
            Point::new(center.x + 8.0, center.y),
        ] {
            ctx.scene.push(DrawOp::DrawLine {
                p0: center,
                p1: end,
                stroke_width: 1.8,
                color: fg,
            });
        }
    } else {
        ctx.scene.push(DrawOp::StrokeCircle {
            center,
            radius: 16.0,
            stroke_width: 2.4,
            color: ctx.tokens.accent,
        });
        ctx.scene.push(DrawOp::StrokeCircle {
            center,
            radius: 10.0,
            stroke_width: 1.2,
            color: fg,
        });
    }
}
