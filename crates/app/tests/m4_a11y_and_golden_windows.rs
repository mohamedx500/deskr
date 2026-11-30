//! Phase 4 (`M4`) Win32 UI Automation (`IRawElementProviderSimple`) and Control Center WARP golden tests.
#![cfg(windows)]
#![forbid(unsafe_code)]
#![allow(clippy::expect_used)]

use std::path::PathBuf;

use deskr_center::{CenterNavTab, CenterState, build_center_scene};
use deskr_core::ThemeMode;
use deskr_platform::{AccessibleSurfaceRole, OsVisualPreferences, SurfacePresentationMode};
use deskr_platform_windows::center_window::CenterWindow;
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
use deskr_platform_windows::ole_drag_drop::OleStaGuard;
use deskr_platform_windows::uia_provider::query_hwnd_uia_snapshot;
use deskr_platform_windows::wic_preblur::save_premul_bgra8_png;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::FrameScene;

#[test]
fn uia_server_provider_exposes_names_roles_and_arabic_updates() {
    let _com = OleStaGuard::init().expect("COM STA");

    let box_win = DesktopLayerWindow::create(
        0,
        &DesktopWindowConfig {
            title: "Projects".to_owned(),
            x: -32_000,
            y: -32_000,
            width: 320,
            height: 220,
            presentation: SurfacePresentationMode::LayeredBitmap,
            corner_radius_px: 12,
        },
    )
    .expect("box window");
    box_win.set_accessible_metadata(
        AccessibleSurfaceRole::DesktopBox,
        "Projects",
        "Desktop Box",
        "deskr.box.1",
    );
    let snap = query_hwnd_uia_snapshot(box_win.raw_hwnd()).expect("UIA box snapshot");
    assert_eq!(snap.name, "Projects");
    assert_eq!(snap.control_type, 50026);
    assert_eq!(snap.localized_control_type, "Desktop Box");
    assert_eq!(snap.automation_id, "deskr.box.1");

    box_win.set_accessible_metadata(
        AccessibleSurfaceRole::DesktopBox,
        "صندوق المشاريع",
        "صندوق سطح المكتب",
        "deskr.box.1",
    );
    let snap_ar = query_hwnd_uia_snapshot(box_win.raw_hwnd()).expect("UIA Arabic box snapshot");
    assert_eq!(snap_ar.name, "صندوق المشاريع");
    assert_eq!(snap_ar.localized_control_type, "صندوق سطح المكتب");

    box_win.set_accessible_metadata(
        AccessibleSurfaceRole::DesktopWidget,
        "Clock",
        "Desktop Widget",
        "deskr.widget.1",
    );
    let snap_widget = query_hwnd_uia_snapshot(box_win.raw_hwnd()).expect("UIA widget snapshot");
    assert_eq!(snap_widget.control_type, 50033);
    assert_eq!(snap_widget.automation_id, "deskr.widget.1");

    verify_center_window_uia();
}

fn verify_center_window_uia() {
    let center_win = CenterWindow::create_offscreen_for_test("deskr Control Center", 900, 620)
        .expect("center window");
    let c_snap = query_hwnd_uia_snapshot(center_win.raw_hwnd()).expect("UIA center snapshot");
    assert_eq!(c_snap.name, "deskr Control Center");
    assert_eq!(c_snap.control_type, 50032);
    assert_eq!(c_snap.automation_id, "deskr.center");

    center_win.set_accessible_metadata("مركز تحكم deskr", "مركز التحكم");
    let c_ar = query_hwnd_uia_snapshot(center_win.raw_hwnd()).expect("UIA Arabic center snapshot");
    assert_eq!(c_ar.name, "مركز تحكم deskr");
    assert_eq!(c_ar.localized_control_type, "مركز التحكم");
}

fn populated_center_state(locale: &str, theme_mode: ThemeMode) -> CenterState {
    let mut state = CenterState::new(OsVisualPreferences::default(), "26300".to_owned());
    state.config.general.first_run_completed = true;
    state.config.general.locale = locale.to_owned();
    state.config.appearance.theme_mode = theme_mode;
    state.config.widgets.enabled = true;
    state.config.widgets.ensure_default_four("PRIMARY");
    state
}

#[test]
fn golden_warp_control_center_all_tabs_themes_rtl_and_four_dpis() {
    let mut renderer = D2dRenderer::new_warp().expect("WARP renderer");
    let all_tabs = [
        CenterNavTab::Boxes,
        CenterNavTab::Wallpapers,
        CenterNavTab::Themes,
        CenterNavTab::Widgets,
        CenterNavTab::Cursors,
        CenterNavTab::Settings,
    ];
    let configs = [
        ("en", ThemeMode::Dark),
        ("en", ThemeMode::Light),
        ("en", ThemeMode::HighContrast),
        ("ar", ThemeMode::Dark),
    ];

    // 1. Verify all 6 tabs across Dark, Light, HighContrast, and Arabic RTL at 96 DPI.
    for (locale, mode) in configs {
        let mut state = populated_center_state(locale, mode);
        for tab in all_tabs {
            state.nav = tab;
            let mut scene = FrameScene::default();
            let hits = build_center_scene(&state, 960.0, 640.0, &mut scene);
            assert!(!hits.is_empty(), "hits empty for {tab:?} ({locale})");
            let (w, h, px) = renderer
                .render_scene_offscreen_bgra(&scene, 96.0)
                .expect("WARP render center");
            assert_eq!((w, h), (960, 640));
            let non_zero = px.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
            assert_eq!(non_zero, (w * h) as usize, "opaque background on {tab:?}");
        }
    }

    // 2. Verify 100% / 125% / 150% / 200% DPI scaling on Cursors & Wizard views.
    let mut cursors_state = populated_center_state("en", ThemeMode::Dark);
    cursors_state.nav = CenterNavTab::Cursors;
    for &(dpi, exp_w, exp_h) in &[
        (96.0, 960, 640),
        (120.0, 1200, 800),
        (144.0, 1440, 960),
        (192.0, 1920, 1280),
    ] {
        let mut scene = FrameScene::default();
        let _ = build_center_scene(&cursors_state, 960.0, 640.0, &mut scene);
        let (w, h, px) = renderer
            .render_scene_offscreen_bgra(&scene, dpi)
            .expect("WARP DPI render");
        assert_eq!((w, h), (exp_w, exp_h));
        assert!(px.iter().any(|&b| b > 0));
    }

    maybe_export_golden_screenshots(&mut renderer);
}

fn maybe_export_golden_screenshots(renderer: &mut D2dRenderer) {
    if std::env::var("DESKR_EXPORT_GOLDEN_PNGS").as_deref() != Ok("1") {
        return;
    }
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .join("docs")
        .join("screenshots");
    let _ = std::fs::create_dir_all(&out_dir);

    let shots = [
        (
            "en",
            ThemeMode::Dark,
            CenterNavTab::Cursors,
            "center_cursors_preview.png",
        ),
        (
            "ar",
            ThemeMode::Dark,
            CenterNavTab::Themes,
            "center_themes_ar_rtl.png",
        ),
        (
            "en",
            ThemeMode::Light,
            CenterNavTab::Widgets,
            "center_widgets_light.png",
        ),
    ];
    for (locale, mode, tab, filename) in shots {
        let mut state = populated_center_state(locale, mode);
        state.nav = tab;
        let mut scene = FrameScene::default();
        let _ = build_center_scene(&state, 960.0, 640.0, &mut scene);
        let (w, h, px) = renderer
            .render_scene_offscreen_bgra(&scene, 96.0)
            .expect("render screenshot");
        save_premul_bgra8_png(&out_dir.join(filename), w, h, &px).expect("save golden PNG");
    }
}
