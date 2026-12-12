//! Unit tests for [`super::BoxAnimRegistry`] (fade deadlines, reduce-motion, live reflow).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use deskr_core::{BoxPlacement, DesktopDocument, MotionConfig, RectDip, ReduceMotionMode};
use deskr_platform::OsVisualPreferences;

use super::*;

#[test]
fn cursor_away_fade_arms_deadline_and_settles_to_zero_active() {
    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Files", "Main", BoxPlacement::default())
        .expect("create");
    let motion = MotionConfig::default();
    let os = OsVisualPreferences::default();
    let mut reg = BoxAnimRegistry::default();
    let mut pls = BTreeMap::new();
    pls.insert(
        box_id,
        BoxPlacement {
            rect_dip: RectDip {
                x: 20.0,
                y: 20.0,
                width: 320.0,
                height: 240.0,
            },
            ..BoxPlacement::default()
        },
    );
    reg.sync_workspace(doc.state(), &pls, true, &motion, true);
    let t0 = Instant::now();
    let s0 = reg.step(t0, &motion, &os);
    assert!(!s0.any_active);

    reg.on_pointer_leave(box_id, t0, true, 800, false, &motion, false);
    let s1 = reg.step(t0 + Duration::from_millis(100), &motion, &os);
    assert!(s1.next_deadline.is_some());
    assert!(!s1.any_active);

    let mut t = t0 + Duration::from_millis(805);
    for _ in 0..40 {
        let res = reg.step(t, &motion, &os);
        t += Duration::from_millis(16);
        if !res.any_active && res.next_deadline.is_none() {
            break;
        }
    }
    assert!(!reg.any_active());
    let snap = reg.snapshot(box_id).expect("snapshot");
    assert!((snap.surface_opacity - 0.45).abs() < 0.02);
}

#[test]
fn reduce_motion_instant_and_cross_fade_behave_per_spec() {
    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Media", "Main", BoxPlacement::default())
        .expect("create");
    let mut motion = MotionConfig {
        reduce_motion_mode: ReduceMotionMode::Instant,
        ..MotionConfig::default()
    };
    let os = OsVisualPreferences {
        reduce_animations: true,
        ..OsVisualPreferences::default()
    };
    let mut reg = BoxAnimRegistry::default();
    let mut pls = BTreeMap::new();
    pls.insert(box_id, BoxPlacement::default());
    reg.sync_workspace(doc.state(), &pls, true, &motion, os.reduce_animations);
    assert!(!reg.any_active());

    motion.reduce_motion_mode = ReduceMotionMode::CrossFade;
    reg.on_tab_switched(box_id, &motion, true);
    assert!(reg.any_active());
    let mut t = Instant::now();
    for _ in 0..12 {
        t += Duration::from_millis(16);
        let _ = reg.step(t, &motion, &os);
    }
    assert!(!reg.any_active());
}

#[test]
fn sync_workspace_every_frame_preserves_cursor_away_fade_and_visual_opacity() {
    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Files", "Main", BoxPlacement::default())
        .expect("create");
    let motion = MotionConfig::default();
    let os = OsVisualPreferences::default();
    let mut reg = BoxAnimRegistry::default();
    let mut pls = BTreeMap::new();
    pls.insert(box_id, BoxPlacement::default());
    reg.sync_workspace(doc.state(), &pls, true, &motion, false);
    let t0 = Instant::now();
    for i in 0..30 {
        reg.sync_workspace(doc.state(), &pls, true, &motion, false);
        let _ = reg.step(t0 + Duration::from_millis(i * 16), &motion, &os);
    }

    reg.on_pointer_leave(box_id, t0, true, 200, false, &motion, false);
    let mut t = t0 + Duration::from_millis(205);
    for _ in 0..50 {
        reg.sync_workspace(doc.state(), &pls, true, &motion, false);
        let res = reg.step(t, &motion, &os);
        t += Duration::from_millis(16);
        if !res.any_active && res.next_deadline.is_none() {
            break;
        }
    }
    assert!(!reg.any_active());
    let snap = reg.snapshot(box_id).expect("snapshot");
    assert!(
        (snap.surface_opacity - 0.45).abs() < 0.02,
        "expected settled away opacity 0.45, got {}",
        snap.surface_opacity
    );
    assert!(
        snap.visual_opacity < 0.6,
        "expected visual_opacity < 0.6, got {}",
        snap.visual_opacity
    );
}

#[test]
fn away_opacity_above_active_and_disabling_fade_work_cleanly() {
    use deskr_core::BoxAppearance;

    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box_with_appearance(
            "BrightAway",
            "Main",
            BoxPlacement::default(),
            BoxAppearance {
                opacity: 0.40,
                away_opacity: 0.85,
                ..BoxAppearance::default()
            },
        )
        .expect("create");
    let motion = MotionConfig::default();
    let os = OsVisualPreferences::default();
    let mut reg = BoxAnimRegistry::default();
    let mut pls = BTreeMap::new();
    pls.insert(box_id, BoxPlacement::default());
    reg.sync_workspace_with_prefs(doc.state(), &pls, true, &motion, false, true, 13.0, 1.0);

    let t0 = Instant::now();
    reg.on_pointer_leave(box_id, t0, true, 50, false, &motion, false);
    let mut t = t0 + Duration::from_millis(60);
    for _ in 0..40 {
        let _ = reg.step(t, &motion, &os);
        t += Duration::from_millis(16);
    }
    let away_snap = reg.snapshot(box_id).expect("away snap");
    assert!(
        (away_snap.backdrop_opacity * away_snap.visual_opacity - 0.85).abs() < 0.03,
        "expected effective away opacity ~0.85, got {}",
        away_snap.backdrop_opacity * away_snap.visual_opacity
    );

    // Disabling cursor_away_fade_enabled while faded restores active opacity (0.40).
    reg.sync_workspace_with_prefs(doc.state(), &pls, true, &motion, false, false, 13.0, 1.0);
    for _ in 0..40 {
        let _ = reg.step(t, &motion, &os);
        t += Duration::from_millis(16);
    }
    let restored_snap = reg.snapshot(box_id).expect("restored snap");
    assert!((restored_snap.surface_opacity - 0.40).abs() < 0.03);
}

fn step_anim_frames(
    reg: &mut BoxAnimRegistry,
    doc: &DesktopDocument,
    pls: &BTreeMap<BoxId, BoxPlacement>,
    t: &mut Instant,
    motion: &MotionConfig,
    os: &OsVisualPreferences,
) {
    for _ in 0..60 {
        reg.sync_workspace(doc.state(), pls, true, motion, false);
        let _ = reg.step(*t, motion, os);
        *t += Duration::from_millis(16);
    }
}

#[test]
fn auto_rollup_expands_full_height_respects_grace_delay_and_hold_open() {
    let mut doc = DesktopDocument::new(4);
    let pl = BoxPlacement {
        rect_dip: RectDip::new(20.0, 20.0, 340.0, 340.0),
        ..BoxPlacement::default()
    };
    let (box_id, _) = doc.create_box("Auto", "Main", pl.clone()).expect("create");
    doc.set_box_auto_rollup(box_id, true).expect("enable auto");
    let (motion, os) = (MotionConfig::default(), OsVisualPreferences::default());
    let mut reg = BoxAnimRegistry::default();
    let pls = BTreeMap::from([(box_id, pl)]);
    reg.sync_workspace(doc.state(), &pls, true, &motion, false);

    let s0 = reg.snapshot(box_id).expect("s0");
    assert!(s0.is_rolled_up && s0.animated_height <= 40.0);

    let mut t = Instant::now();
    reg.on_pointer_enter(box_id, &motion, false);
    step_anim_frames(&mut reg, &doc, &pls, &mut t, &motion, &os);
    let s_open = reg.snapshot(box_id).expect("open");
    assert!(!s_open.is_rolled_up && (s_open.animated_height - 340.0).abs() < 2.0);

    reg.on_pointer_leave(box_id, t, false, 800, true, &motion, false);
    let _ = reg.step(t + Duration::from_millis(600), &motion, &os);
    assert!(!reg.snapshot(box_id).expect("held").is_rolled_up);

    t += Duration::from_millis(610);
    reg.sync_hold_open(box_id, false, t, &motion, false);
    assert!(
        reg.step(t + Duration::from_millis(50), &motion, &os)
            .next_deadline
            .is_some()
    );
    assert!(!reg.snapshot(box_id).expect("grace").is_rolled_up);

    t += Duration::from_millis(AUTO_ROLLUP_DELAY_MS + 10);
    step_anim_frames(&mut reg, &doc, &pls, &mut t, &motion, &os);
    let s_closed = reg.snapshot(box_id).expect("closed");
    assert!(s_closed.is_rolled_up && s_closed.animated_height <= 40.0);

    doc.set_box_auto_rollup(box_id, false)
        .expect("disable auto");
    step_anim_frames(&mut reg, &doc, &pls, &mut t, &motion, &os);
    let s_off = reg.snapshot(box_id).expect("off");
    assert!(!s_off.is_rolled_up && (s_off.animated_height - 340.0).abs() < 2.0);
}

#[test]
fn auto_rollup_fast_tracks_far_departure_and_expedite() {
    let mut doc = DesktopDocument::new(4);
    let pl = BoxPlacement {
        rect_dip: RectDip::new(20.0, 20.0, 340.0, 300.0),
        ..BoxPlacement::default()
    };
    let (box_id, _) = doc.create_box("Fast", "Main", pl.clone()).expect("create");
    doc.set_box_auto_rollup(box_id, true).expect("enable auto");
    let (motion, os) = (MotionConfig::default(), OsVisualPreferences::default());
    let mut reg = BoxAnimRegistry::default();
    let pls = BTreeMap::from([(box_id, pl)]);
    reg.sync_workspace(doc.state(), &pls, true, &motion, false);

    let mut t = Instant::now();
    reg.on_pointer_enter(box_id, &motion, false);
    step_anim_frames(&mut reg, &doc, &pls, &mut t, &motion, &os);

    // Far leave collapses immediately after AUTO_ROLLUP_FAR_DELAY_MS (20ms), not 120ms.
    reg.on_pointer_leave_with_proximity(box_id, t, false, 800, false, true, &motion, false);
    assert!(reg.has_pending_rollup_deadline());
    let _ = reg.step(
        t + Duration::from_millis(AUTO_ROLLUP_FAR_DELAY_MS + 2),
        &motion,
        &os,
    );
    assert!(reg.snapshot(box_id).expect("far closed").is_rolled_up);
    assert!(!reg.has_pending_rollup_deadline());

    // Near leave can be expedited immediately when cursor keeps moving away.
    t += Duration::from_millis(400);
    reg.on_pointer_enter(box_id, &motion, false);
    step_anim_frames(&mut reg, &doc, &pls, &mut t, &motion, &os);
    reg.on_pointer_leave_with_proximity(box_id, t, false, 800, false, false, &motion, false);
    assert!(reg.has_pending_rollup_for(box_id));
    let t_exp = t + Duration::from_millis(16);
    assert!(reg.expedite_rollup_now(box_id, t_exp));
    let _ = reg.step(t_exp, &motion, &os);
    assert!(reg.snapshot(box_id).expect("expedited").is_rolled_up);
}
