use deskr_core::{
    BoxId, SnapshotId, SnapshotKind, TabId, TabSource, ThemeMode, TitleVisibility, ViewMode,
};
use deskr_ipc::{BoxDetailsInfo, BoxSummary, HostStatusInfo, SnapshotSummary, TabDetailsInfo};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::{Point, blend_over, rendered_contrast};

use super::*;

fn is_button_text_bounds(bounds: Rect, hits: &[CenterHitEntry]) -> bool {
    hits.iter().any(|h| {
        (bounds.x - (h.rect.x + 10.0)).abs() < 0.05
            && (bounds.y - (h.rect.y + 6.0)).abs() < 0.05
            && (bounds.height - (h.rect.height - 12.0)).abs() < 0.05
    })
}

fn assert_scene_invariants(tag: &str, state: &CenterState, w: f32, h: f32) {
    let mut scene = FrameScene::default();
    let hits = build_center_scene(state, w, h, &mut scene);
    let surf = match scene.ops.first() {
        Some(DrawOp::FillRoundedRect { color, .. }) => *color,
        _ => panic!("{tag}: expected backdrop FillRoundedRect"),
    };
    for (i, a) in hits.iter().enumerate() {
        assert!(
            a.rect.x >= 0.0 && a.rect.right() <= w && a.rect.width > 0.0,
            "{tag}: hit[{i}] out of [0, {w}]: {:?}",
            a.rect
        );
        for (j, b) in hits.iter().enumerate().skip(i + 1) {
            assert!(
                a.rect.intersect(b.rect).is_none(),
                "{tag}: overlapping hits[{i}]={:?} and [{j}]={:?}",
                a.rect,
                b.rect
            );
        }
    }
    for op in &scene.ops {
        if let DrawOp::DrawText { request } = op {
            assert_text_op_invariants(tag, request, w, surf, &scene.ops, &hits);
        }
    }
}

fn assert_text_op_invariants(
    tag: &str,
    request: &deskr_ui_kit::TextRequest,
    w: f32,
    surf: deskr_ui_kit::Color,
    ops: &[DrawOp],
    hits: &[CenterHitEntry],
) {
    assert!(
        request.bounds.x >= 0.0 && request.bounds.right() <= w,
        "{tag}: text {:?} bounds out of [0, {w}]: {:?}",
        request.text,
        request.bounds
    );
    if !is_button_text_bounds(request.bounds, hits) {
        for (i, h_entry) in hits.iter().enumerate() {
            assert!(
                request.bounds.intersect(h_entry.rect).is_none(),
                "{tag}: non-button text {:?} {:?} overlaps hit[{i}]={:?}",
                request.text,
                request.bounds,
                h_entry.rect
            );
        }
    }
    let pt = Point::new(request.bounds.x + 2.0, request.bounds.y + 2.0);
    let mut bg = surf;
    for fill_op in ops {
        if let DrawOp::FillRoundedRect { rect, color, .. } = fill_op
            && rect.contains(pt)
        {
            bg = blend_over(*color, bg);
        }
    }
    let cr = rendered_contrast(request.style.color, bg);
    assert!(cr >= 4.5, "{tag} text={:?} cr={cr:.3} < 4.5", request.text);
    assert!(
        request.style.font_size <= request.bounds.height + 0.5,
        "{tag} text={:?} font_size={:.1} clipped in height={:.1}",
        request.text,
        request.style.font_size,
        request.bounds.height
    );
}

fn hc_prefs(bg: u32, fg: u32, hi: u32) -> OsVisualPreferences {
    OsVisualPreferences {
        high_contrast: true,
        hc_bg_rgb: bg,
        hc_text_rgb: fg,
        hc_highlight_rgb: hi,
        ..OsVisualPreferences::default()
    }
}

fn sample_boxes_and_details(
    color_rgb: Option<u32>,
) -> (Vec<BoxSummary>, BoxDetailsInfo, Vec<SnapshotSummary>) {
    let boxes = (1..=6u64)
        .map(|i| BoxSummary {
            id: BoxId(i),
            title: format!("Box {i}"),
            active_tab: TabId(1),
            tab_count: 5,
            item_count: 0,
            placement: None,
            auto_rollup: false,
            title_visibility: TitleVisibility::Always,
            opacity: 0.85,
            away_opacity: 0.45,
            color_rgb,
            tab_names: vec!["Main".into()],
        })
        .collect();
    let tabs = (1..=5u64)
        .map(|i| TabDetailsInfo {
            id: TabId(i),
            name: format!("Tab {i}"),
            source: TabSource::Manual,
            sort: Default::default(),
            view: ViewMode::default(),
            item_count: 0,
        })
        .collect();
    let det = BoxDetailsInfo {
        id: BoxId(1),
        title: "Docs".into(),
        active_tab: TabId(1),
        title_visibility: TitleVisibility::Always,
        opacity: 0.85,
        away_opacity: 0.45,
        color_rgb,
        title_font_family: None,
        title_font_size_dip: None,
        auto_rollup: false,
        placement: None,
        tabs,
    };
    let snaps = (1..=3u64)
        .map(|i| SnapshotSummary {
            id: SnapshotId(i),
            created_epoch_secs: i,
            kind: SnapshotKind::Named {
                name: format!("Snap {i}"),
            },
            box_count: 6,
        })
        .collect();
    (boxes, det, snaps)
}

fn theme_configs() -> [(&'static str, ThemeMode, OsVisualPreferences); 5] {
    let light = OsVisualPreferences {
        dark_mode: false,
        ..OsVisualPreferences::default()
    };
    [
        ("dark", ThemeMode::Dark, OsVisualPreferences::default()),
        ("light", ThemeMode::Light, light),
        (
            "hc_w",
            ThemeMode::System,
            hc_prefs(0xFFFFFF, 0x000000, 0x37006E),
        ),
        (
            "hc_b",
            ThemeMode::System,
            hc_prefs(0x000000, 0xFFFFFF, 0x1AEBFF),
        ),
        (
            "hc_d",
            ThemeMode::System,
            hc_prefs(0xFFFBF0, 0x3D3D3D, 0x903909),
        ),
    ]
}

fn check_state_across_views(tag: &str, st: &mut CenterState, w: f32, h: f32) {
    for loc in ["en", "ar"] {
        st.config.general.first_run_completed = false;
        st.wizard.locale = loc.into();
        for step in 1..=3 {
            st.wizard.step = step;
            assert_scene_invariants(&format!("{tag}/{loc}/w{step}"), st, w, h);
        }
        st.config.general.first_run_completed = true;
        st.config.general.locale = loc.into();
        st.nav = CenterNavTab::Boxes;
        assert_scene_invariants(&format!("{tag}/{loc}/boxes"), st, w, h);
        st.nav = CenterNavTab::Wallpapers;
        assert_scene_invariants(&format!("{tag}/{loc}/wallpapers"), st, w, h);
        st.nav = CenterNavTab::Themes;
        assert_scene_invariants(&format!("{tag}/{loc}/themes"), st, w, h);
        st.config.widgets.ensure_default_four("PRIMARY");
        st.nav = CenterNavTab::Widgets;
        assert_scene_invariants(&format!("{tag}/{loc}/widgets"), st, w, h);
        st.nav = CenterNavTab::Cursors;
        assert_scene_invariants(&format!("{tag}/{loc}/cursors"), st, w, h);
        st.nav = CenterNavTab::Settings;
        assert_scene_invariants(&format!("{tag}/{loc}/settings"), st, w, h);
        st.search_query = "pomodoro".into();
        assert_scene_invariants(&format!("{tag}/{loc}/search_hit"), st, w, h);
        st.search_query = "zzz_no_match".into();
        assert_scene_invariants(&format!("{tag}/{loc}/search_empty"), st, w, h);
        st.search_query.clear();
    }
}

#[test]
fn center_scene_fits_without_overlap_or_low_contrast_across_sizes_rtl_and_hc() {
    let (boxes, det_frost, snaps) = sample_boxes_and_details(Some(0xF1F5F9));
    for (w, h) in [(640.0, 480.0), (880.0, 620.0)] {
        for accent in [0x0078D4, 0xFF0000] {
            for (name, mode, mut os) in theme_configs() {
                os.accent_rgb = accent;
                for safe_mode in [false, true] {
                    let mut st = CenterState::new(os, "Windows 11 26300".into());
                    st.config.appearance.theme_mode = mode;
                    st.wizard.theme_mode = mode;
                    st.hovered_idx = Some(1);
                    st.boxes = boxes.clone();
                    st.selected_box = Some(det_frost.clone());
                    st.snapshots = snaps.clone();
                    st.status_banner = if safe_mode {
                        Some("Diagnostics copied to clipboard".into())
                    } else {
                        None
                    };
                    st.status = Some(HostStatusInfo {
                        host_pid: 1,
                        safe_mode,
                        safe_mode_reason: Some("test".into()),
                        recent_crash_count: 3,
                        locale: "en".into(),
                        desktop_icons_hidden: false,
                        box_count: 6,
                    });
                    let tag = format!("{w}x{h}/{name}/{accent:#x}/safe={safe_mode}");
                    check_state_across_views(&tag, &mut st, w, h);
                }
            }
        }
    }
}

#[test]
fn center_640x480_rtl_hc_white_frost_swatch_hover_sweep_has_no_overlap_or_contrast_drop() {
    let (boxes, det_frost, snaps) = sample_boxes_and_details(Some(0xF1F5F9));
    let mut os = hc_prefs(0xFFFFFF, 0x000000, 0x37006E);
    os.accent_rgb = 0x0078D4;
    let mut st = CenterState::new(os, "Windows 11 26300".into());
    st.config.general.first_run_completed = true;
    st.config.general.locale = "ar".into();
    st.config.appearance.theme_mode = ThemeMode::System;
    st.nav = CenterNavTab::Boxes;
    st.boxes = boxes;
    st.selected_box = Some(det_frost);
    st.snapshots = snaps;

    for safe_mode in [false, true] {
        st.status = Some(HostStatusInfo {
            host_pid: 1,
            safe_mode,
            safe_mode_reason: None,
            recent_crash_count: 0,
            locale: "ar".into(),
            desktop_icons_hidden: false,
            box_count: 6,
        });
        for hov in (0..=28).map(Some).chain(std::iter::once(None)) {
            st.hovered_idx = hov;
            assert_scene_invariants(
                &format!("rtl_hc_w_640/safe={safe_mode}/hov={hov:?}"),
                &st,
                640.0,
                480.0,
            );
        }
    }
}

#[test]
fn safe_mode_scroll_sweeps_have_no_overlaps_or_low_contrast_in_en_and_ar() {
    let (boxes, det_frost, snaps) = sample_boxes_and_details(Some(0xF1F5F9));
    for (name, mode, os) in theme_configs() {
        let mut st = CenterState::new(os, "Windows 11 26300".into());
        st.config.general.first_run_completed = true;
        st.config.appearance.theme_mode = mode;
        st.boxes = boxes.clone();
        st.selected_box = Some(det_frost.clone());
        st.snapshots = snaps.clone();
        st.status = Some(HostStatusInfo {
            host_pid: 1,
            safe_mode: true,
            safe_mode_reason: Some("test".into()),
            recent_crash_count: 3,
            locale: "en".into(),
            desktop_icons_hidden: false,
            box_count: 6,
        });
        for loc in ["en", "ar"] {
            st.config.general.locale = loc.into();
            for nav in [
                CenterNavTab::Boxes,
                CenterNavTab::Wallpapers,
                CenterNavTab::Themes,
                CenterNavTab::Cursors,
                CenterNavTab::Settings,
            ] {
                st.nav = nav;
                for scroll_y in [0.0, 60.0, 120.0, 240.0, 400.0] {
                    st.scroll_y = scroll_y;
                    let tag = format!("safe_scroll/{name}/{loc}/{nav:?}/sc={scroll_y}");
                    assert_scene_invariants(&tag, &st, 640.0, 480.0);
                    assert_scene_invariants(&tag, &st, 1280.0, 800.0);
                }
            }
        }
    }
}

#[test]
fn safe_mode_banner_is_visible_at_zero_scroll_and_scrolls_clear_above_body() {
    let mut st = CenterState::new(OsVisualPreferences::default(), "Windows 11 26300".into());
    st.config.general.first_run_completed = true;
    st.status = Some(HostStatusInfo {
        host_pid: 1,
        safe_mode: true,
        safe_mode_reason: None,
        recent_crash_count: 3,
        locale: "en".into(),
        desktop_icons_hidden: false,
        box_count: 0,
    });
    let mut scene = FrameScene::default();
    let hits0 = build_center_scene(&st, 640.0, 480.0, &mut scene);
    let clear0 = hits0
        .iter()
        .find(|h| h.action == CenterAction::ClearSafeMode)
        .expect("clear safe mode at scroll 0");
    assert!(clear0.rect.y >= 20.0 && clear0.rect.bottom() <= 76.0);

    st.scroll_y = 60.0;
    let hits60 = build_center_scene(&st, 640.0, 480.0, &mut scene);
    let clear60 = hits60
        .iter()
        .find(|h| h.action == CenterAction::ClearSafeMode)
        .expect("clear safe mode at scroll 60");
    let create60 = hits60
        .iter()
        .find(|h| h.action == CenterAction::CreateBox)
        .expect("create box at scroll 60");
    assert!(clear60.rect.bottom() <= 0.0);
    assert!(create60.rect.y > 0.0 && clear60.rect.intersect(create60.rect).is_none());
}

#[test]
fn text_scale_2x_does_not_clip_buttons_or_overlap_and_scrolls_to_bottom() {
    let (boxes, det_frost, snaps) = sample_boxes_and_details(Some(0xF1F5F9));
    let os = OsVisualPreferences {
        text_scale_factor: 2.0,
        ..OsVisualPreferences::default()
    };
    let mut st = CenterState::new(os, "Windows 11 26300".into());
    st.config.general.first_run_completed = true;
    st.boxes = boxes;
    st.selected_box = Some(det_frost);
    st.snapshots = snaps;
    for loc in ["en", "ar"] {
        st.config.general.locale = loc.into();
        for nav in [
            CenterNavTab::Boxes,
            CenterNavTab::Wallpapers,
            CenterNavTab::Themes,
            CenterNavTab::Widgets,
            CenterNavTab::Cursors,
            CenterNavTab::Settings,
        ] {
            st.nav = nav;
            st.scroll_y = 0.0;
            assert_scene_invariants(&format!("ts2/{loc}/{nav:?}"), &st, 640.0, 480.0);
            assert_scene_invariants(&format!("ts2_880/{loc}/{nav:?}"), &st, 880.0, 620.0);
        }
    }
    let mut scene = FrameScene::default();
    st.nav = CenterNavTab::Wallpapers;
    let hits = build_center_scene(&st, 640.0, 480.0, &mut scene);
    let max_sc = crate::compute_max_scroll(&hits, st.scroll_y, 480, 96);
    st.scroll_y = max_sc;
    let hits_btm = build_center_scene(&st, 640.0, 480.0, &mut scene);
    assert!(hits_btm.last().is_some_and(|h| h.rect.bottom() <= 480.0));
}
