use deskr_core::{
    AppearanceConfig, CalendarEvent, ClockSkin, LocalWallTime, ThemeMode, WidgetKind, WidgetsConfig,
};

use crate::{
    DesignTokens, DrawOp, FrameScene, LayoutDirection, OsVisualSnapshot, WidgetHitAction,
    WidgetLabels, WidgetSceneInput, build_widget_scene, rendered_contrast,
};

#[test]
fn all_four_widgets_render_valid_rtl_and_wcag_scenes_across_skins_and_modes() {
    let mut cfg = WidgetsConfig::default();
    cfg.ensure_default_four("MON-1");
    cfg.instances[1].calendar.agenda_events.push(CalendarEvent {
        summary: "Phase 3 Review".into(),
        date_ymd: 20261201,
        start_hm: Some((14, 0)),
        location: None,
    });
    let labels = WidgetLabels::default();
    let wt = LocalWallTime {
        hour: 14,
        minute: 35,
        second: 20,
    };

    for mode in [ThemeMode::Light, ThemeMode::Dark, ThemeMode::HighContrast] {
        let app = AppearanceConfig {
            theme_mode: mode,
            ..AppearanceConfig::default()
        };
        let os = OsVisualSnapshot {
            high_contrast: mode == ThemeMode::HighContrast,
            dark_mode: mode == ThemeMode::Dark,
            ..OsVisualSnapshot::default()
        };
        for (locale, dir) in [("en", LayoutDirection::Ltr), ("ar", LayoutDirection::Rtl)] {
            let tokens =
                DesignTokens::resolve(&app, &os, "Windows 11 26300", dir == LayoutDirection::Rtl);
            for inst in &mut cfg.instances {
                if inst.kind == WidgetKind::Clock {
                    for skin in [
                        ClockSkin::Digital,
                        ClockSkin::AnalogMinimal,
                        ClockSkin::AnalogClassic,
                    ] {
                        inst.clock.skin = skin;
                        verify_single_widget(inst, locale, dir, wt, &labels, &tokens);
                    }
                } else {
                    verify_single_widget(inst, locale, dir, wt, &labels, &tokens);
                }
            }
        }
    }
}

fn verify_single_widget(
    inst: &deskr_core::WidgetInstance,
    locale: &str,
    dir: LayoutDirection,
    wt: LocalWallTime,
    labels: &WidgetLabels<'_>,
    tokens: &DesignTokens,
) {
    let mut scene = FrameScene::default();
    let input = WidgetSceneInput {
        instance: inst,
        width_dip: inst.placement.rect_dip.width,
        height_dip: inst.placement.rect_dip.height,
        dir,
        locale,
        local_time: wt,
        unix_secs: 1_795_915_800,
        pomodoro_running: inst.kind == WidgetKind::Pomodoro,
        notes_focused: inst.kind == WidgetKind::Notes,
        labels,
    };
    let hits = build_widget_scene(&input, tokens, &mut scene);
    assert!(scene.validate().is_ok());
    assert!(hits.iter().any(|h| h.action == WidgetHitAction::TogglePin));
    if inst.kind == WidgetKind::Pomodoro {
        assert!(
            hits.iter()
                .any(|h| h.action == WidgetHitAction::PomodoroToggleRun)
        );
    }
    let bg = crate::Color::rgb(
        tokens.surface_bg.r,
        tokens.surface_bg.g,
        tokens.surface_bg.b,
    );
    for op in &scene.ops {
        if let DrawOp::DrawText { request } = op {
            let cr = rendered_contrast(request.style.color, bg);
            assert!(
                cr >= 4.5,
                "low widget contrast {cr:.2} for {:?}",
                request.text
            );
        }
    }
}
