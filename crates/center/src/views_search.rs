//! Instant cross-section Settings Search bar and filtered results for `--center` (`M3`).

use deskr_core::{ThemeMode, WidgetKind};
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterNavTab, CenterState};

struct SearchCandidate {
    label: String,
    keywords: &'static str,
    action: CenterAction,
}

pub(crate) fn draw_search_bar(
    state: &CenterState,
    cat: &LocaleCatalog,
    w: f32,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let btn_h = ctx.row_h(32.0);
    let has_q = !state.search_query.is_empty();
    let clear_w = if has_q { 84.0 } else { 0.0 };
    let bar_w = (w - 232.0 - if has_q { clear_w + 8.0 } else { 0.0 }).max(180.0);
    let display = if has_q {
        if state.search_focused {
            format!("{}|", state.search_query)
        } else {
            state.search_query.clone()
        }
    } else if state.search_focused {
        format!("| {}", cat.center.search_placeholder)
    } else {
        cat.center.search_placeholder.clone()
    };

    ctx.push_button(
        Rect::new(212.0, y, bar_w, btn_h),
        &display,
        state.search_focused,
        CenterAction::FocusSearch,
    );
    draw_search_icon(y, btn_h, state.search_focused, ctx);
    if has_q {
        ctx.push_button(
            Rect::new(212.0 + bar_w + 8.0, y, clear_w, btn_h),
            &cat.center.search_clear,
            false,
            CenterAction::ClearSearch,
        );
    }
    y + btn_h + 12.0
}

fn draw_search_icon(y: f32, btn_h: f32, focused: bool, ctx: &mut UiCtx<'_>) {
    let icon = mirror_rect(
        ctx.container_w,
        Rect::new(224.0, y + (btn_h - 12.0) * 0.5, 12.0, 12.0),
        ctx.dir,
    );
    let fg = if focused {
        ctx.tokens.accent
    } else {
        ctx.tokens.text_secondary
    };
    ctx.scene.push(DrawOp::StrokeCircle {
        center: Point::new(icon.x + 5.0, icon.y + 5.0),
        radius: 4.2,
        stroke_width: 1.4,
        color: fg,
    });
    ctx.scene.push(DrawOp::DrawLine {
        p0: Point::new(icon.x + 8.0, icon.y + 8.0),
        p1: Point::new(icon.x + 11.2, icon.y + 11.2),
        stroke_width: 1.5,
        color: fg,
    });
}

pub(crate) fn build_search_results_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let needle = state.search_query.trim().to_lowercase();
    let candidates = collect_searchable_controls(cat);
    let matches: Vec<_> = candidates
        .into_iter()
        .filter(|c| {
            c.label.to_lowercase().contains(&needle) || c.keywords.contains(needle.as_str())
        })
        .collect();

    if matches.is_empty() {
        ctx.push_text(
            Rect::new(body.x, body.y, body.width, ctx.line_h(24.0)),
            &cat.center.search_no_matches,
            13.0,
            false,
            ctx.tokens.text_secondary,
        );
        return;
    }

    let mut row = FlowRow::new(body.x, body.y, body.right(), ctx.row_h(34.0), 8.0, 8.0);
    for item in matches {
        let w = (item.label.chars().count() as f32 * 8.5 + 36.0).clamp(160.0, body.width);
        ctx.push_button(row.next_rect(w), &item.label, false, item.action);
    }
}

fn cand(nav: &str, item: &str, keywords: &'static str, action: CenterAction) -> SearchCandidate {
    SearchCandidate {
        label: format!("{nav}: {item}"),
        keywords,
        action,
    }
}

fn collect_searchable_controls(cat: &LocaleCatalog) -> Vec<SearchCandidate> {
    let mut out = collect_feature_candidates(cat);
    out.extend(collect_settings_candidates(cat));
    out
}

fn collect_feature_candidates(cat: &LocaleCatalog) -> Vec<SearchCandidate> {
    let c = &cat.center;
    let w = &cat.widgets;
    vec![
        cand(
            &c.nav_boxes,
            &c.create_box_btn,
            "box create new folder tab snap",
            CenterAction::CreateBox,
        ),
        cand(
            &c.nav_boxes,
            &c.frosted_glass,
            "blur glass frosted opacity appearance",
            CenterAction::ToggleFrostedGlass,
        ),
        cand(
            &c.nav_wallpapers,
            &c.wallpapers_heading,
            "wallpaper background slideshow day night auto pause",
            CenterAction::SelectNav(CenterNavTab::Wallpapers),
        ),
        cand(
            &c.nav_themes,
            &c.themes_heading,
            "theme deskrtheme taskbar icon size spacing revert",
            CenterAction::SelectNav(CenterNavTab::Themes),
        ),
        cand(
            &c.nav_widgets,
            &w.enable_host,
            "widget clock analog world calendar ics notes pomodoro timer",
            CenterAction::SelectNav(CenterNavTab::Widgets),
        ),
        cand(
            &c.nav_widgets,
            &w.add_clock,
            "clock digital analog world time",
            CenterAction::AddWidget(WidgetKind::Clock),
        ),
        cand(
            &c.nav_widgets,
            &w.add_calendar,
            "calendar date agenda ics event",
            CenterAction::AddWidget(WidgetKind::DateCalendar),
        ),
        cand(
            &c.nav_widgets,
            &w.add_notes,
            "notes sticky memo text",
            CenterAction::AddWidget(WidgetKind::Notes),
        ),
    ]
}

fn collect_settings_candidates(cat: &LocaleCatalog) -> Vec<SearchCandidate> {
    let c = &cat.center;
    let w = &cat.widgets;
    vec![
        cand(
            &c.nav_widgets,
            &w.add_pomodoro,
            "pomodoro timer focus break countdown",
            CenterAction::AddWidget(WidgetKind::Pomodoro),
        ),
        cand(
            &c.nav_cursors,
            &c.cur_enable,
            "cursor pointer svg cur ani ripple spotlight size",
            CenterAction::SelectNav(CenterNavTab::Cursors),
        ),
        cand(
            &c.nav_settings,
            &c.locale_ar,
            "language arabic rtl english locale",
            CenterAction::SetLocale("ar".to_owned()),
        ),
        cand(
            &c.nav_settings,
            &c.locale_en,
            "language english ltr locale",
            CenterAction::SetLocale("en".to_owned()),
        ),
        cand(
            &c.nav_settings,
            &c.theme_dark,
            "dark mode theme appearance",
            CenterAction::SetThemeMode(ThemeMode::Dark),
        ),
        cand(
            &c.nav_settings,
            &c.autostart,
            "autostart startup boot login",
            CenterAction::ToggleAutostart,
        ),
        cand(
            &c.nav_settings,
            &c.restore_defaults,
            "restore defaults reset windows",
            CenterAction::RestoreDefaults,
        ),
    ]
}
