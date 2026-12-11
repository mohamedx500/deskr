//! Phase 4 (`M4`) WARP golden pixel tests across empty boxes, 4 core widgets, themes, RTL, and 100/125/150/200% DPI.
#![allow(clippy::expect_used)]

use deskr_core::{
    BoxId, BoxViewKind, CalendarEvent, ClockSkin, IconSize, LocalWallTime, TabId, TitleVisibility,
    ViewMode, WidgetId, WidgetInstance, WidgetKind, WidgetsConfig,
};
use deskr_ui_kit::{
    BoxSceneInput, BoxTabPillView, Color, DesignTokens, FrameScene, LayoutDirection, WidgetLabels,
    WidgetSceneInput, build_box_scene, build_widget_scene,
};

use crate::D2dRenderer;

fn count_opaque_pixels(bgra: &[u8]) -> usize {
    bgra.as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 0)
        .count()
}

fn build_empty_dropzone_box(
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
) -> FrameScene {
    let tabs = [BoxTabPillView {
        id: TabId(1),
        label: if dir == LayoutDirection::Rtl {
            "عام"
        } else {
            "General"
        },
    }];
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Medium,
        show_names: true,
    };
    let input = BoxSceneInput {
        box_id: BoxId(9),
        title: if dir == LayoutDirection::Rtl {
            "صندوق فارغ"
        } else {
            "Empty Box"
        },
        width: 320.0,
        height: 220.0,
        animated_height: 220.0,
        surface_opacity: 0.90,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: true,
        box_color_rgb: None,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs: &tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items: &[],
        view: &view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: if dir == LayoutDirection::Rtl {
            "اسحب الملفات إلى هنا"
        } else {
            "Drop files or shortcuts here"
        },
        rubber_band: None,
        drag_over_box: true,
    };
    let mut scene = FrameScene::default();
    let _ = build_box_scene(&input, tokens, dir, locale, &mut scene);
    scene
}

#[test]
fn golden_warp_empty_dropzone_box_across_100_125_150_200_dpi_and_rtl() {
    let mut renderer = D2dRenderer::new_warp().expect("WARP renderer");
    let accent = Color::rgb(0x00, 0x78, 0xD4);
    let palettes = [
        (
            "dark_ltr",
            DesignTokens::dark(accent, false),
            LayoutDirection::Ltr,
            "en",
        ),
        (
            "light_ltr",
            DesignTokens::light(accent, false),
            LayoutDirection::Ltr,
            "en",
        ),
        (
            "hc_ltr",
            DesignTokens::high_contrast(accent, false),
            LayoutDirection::Ltr,
            "en",
        ),
        (
            "dark_rtl",
            DesignTokens::dark(accent, true),
            LayoutDirection::Rtl,
            "ar",
        ),
    ];
    for (name, tokens, dir, locale) in &palettes {
        let scene = build_empty_dropzone_box(tokens, *dir, locale);
        for &(dpi, exp_w, exp_h) in &[
            (96.0, 320, 220),
            (120.0, 400, 275),
            (144.0, 480, 330),
            (192.0, 640, 440),
        ] {
            let (w, h, px) = renderer
                .render_scene_offscreen_bgra(&scene, dpi)
                .expect(name);
            assert_eq!((w, h), (exp_w, exp_h), "{name} @ {dpi}");
            assert_eq!(px[3], 0, "rounded top-left corner transparent for {name}");
            assert!(
                count_opaque_pixels(&px) > (w * h / 2) as usize,
                "interior drawn for {name} @ {dpi}"
            );
        }
    }
}

fn sample_four_widgets() -> Vec<WidgetInstance> {
    let mut wcfg = WidgetsConfig {
        enabled: true,
        instances: Vec::new(),
    };
    wcfg.ensure_default_four("PRIMARY");
    if let Some(cal) = wcfg
        .instances
        .iter_mut()
        .find(|i| i.kind == WidgetKind::DateCalendar)
    {
        cal.calendar.agenda_events.push(CalendarEvent {
            summary: "v1.0 Release Review".to_owned(),
            date_ymd: 20261130,
            start_hm: Some((14, 30)),
            location: Some("Room A".to_owned()),
        });
    }
    let mut analog =
        WidgetInstance::new_default(WidgetId(5), WidgetKind::Clock, "PRIMARY", 40.0, 40.0);
    analog.clock.skin = ClockSkin::AnalogClassic;
    analog.clock.show_seconds = true;
    wcfg.instances.push(analog);
    wcfg.instances
}

fn arabic_widget_labels() -> WidgetLabels<'static> {
    WidgetLabels {
        clock_title: "الساعة",
        calendar_title: "التقويم",
        notes_title: "الملاحظات",
        pomodoro_title: "بومودورو",
        pinned_label: "مثبت",
        unpinned_label: "تثبيت",
        import_ics: "استيراد .ics",
        empty_agenda: "لا توجد أحداث قادمة",
        pomo_focus: "تركيز",
        pomo_break: "استراحة",
        pomo_start: "بدء",
        pomo_pause: "إيقاف",
        pomo_reset: "إعادة",
        pomo_skip: "تخطي",
    }
}

fn verify_widget_in_mode(
    renderer: &mut D2dRenderer,
    inst: &WidgetInstance,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    labels: &WidgetLabels<'_>,
) {
    let mut scene = FrameScene::default();
    let input = WidgetSceneInput {
        instance: inst,
        width_dip: inst.placement.rect_dip.width,
        height_dip: inst.placement.rect_dip.height,
        dir,
        locale,
        local_time: LocalWallTime {
            hour: 14,
            minute: 35,
            second: 22,
        },
        unix_secs: 1_795_915_800,
        pomodoro_running: true,
        notes_focused: true,
        labels,
    };
    let _ = build_widget_scene(&input, tokens, &mut scene);
    for &dpi in &[96.0_f32, 120.0, 144.0, 192.0] {
        let (w, h, px) = renderer
            .render_scene_offscreen_bgra(&scene, dpi)
            .expect("render widget");
        assert_eq!(px[3], 0, "widget corner transparent @ {dpi}");
        assert!(
            count_opaque_pixels(&px) > (w * h / 2) as usize,
            "widget {:?} interior opaque in {locale} @ {dpi}",
            inst.kind
        );
    }
}

#[test]
fn golden_warp_all_four_core_widgets_themes_rtl_and_four_dpis() {
    let mut renderer = D2dRenderer::new_warp().expect("WARP renderer");
    let accent = Color::rgb(0x00, 0x78, 0xD4);
    let widgets = sample_four_widgets();
    let labels_en = WidgetLabels::default();
    let labels_ar = arabic_widget_labels();
    let modes = [
        (
            DesignTokens::dark(accent, false),
            LayoutDirection::Ltr,
            "en",
            &labels_en,
        ),
        (
            DesignTokens::light(accent, false),
            LayoutDirection::Ltr,
            "en",
            &labels_en,
        ),
        (
            DesignTokens::high_contrast(accent, false),
            LayoutDirection::Ltr,
            "en",
            &labels_en,
        ),
        (
            DesignTokens::dark(accent, true),
            LayoutDirection::Rtl,
            "ar",
            &labels_ar,
        ),
    ];

    for inst in &widgets {
        for (tokens, dir, locale, labels) in &modes {
            verify_widget_in_mode(&mut renderer, inst, tokens, *dir, locale, labels);
        }
    }
}
