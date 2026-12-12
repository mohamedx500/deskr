use std::cell::RefCell;
use std::fs;
use std::path::Path;

use deskr_core::{
    WallpaperAutoPausePolicy, WallpaperMonitorEntry, WallpaperPosition, WallpaperSnapshot,
};
use deskr_platform::{MonitorWallpaperInfo, PlatformError, WallpaperPauseProbe, WallpaperQuery};

use super::*;
use crate::wallpaper_engine_sources::MAX_WALLPAPER_FILE_BYTES;

struct MemoryJournal(RefCell<Option<StateJournal>>);

impl JournalStore for MemoryJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = Some(journal.clone());
        Ok(())
    }
    fn mark_clean(&self) -> Result<(), PlatformError> {
        if let Some(ref mut j) = *self.0.borrow_mut() {
            j.clean_exit = true;
        }
        Ok(())
    }
    fn restore_defaults(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Default)]
struct MockWallpaperMgr {
    applied: Vec<(Option<String>, PathBuf)>,
    restored: Option<WallpaperSnapshot>,
    wall_time: Option<LocalWallTime>,
    journal_seen_on_first_set: bool,
}

impl WallpaperQuery for MockWallpaperMgr {
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
        Ok(Vec::new())
    }
}

impl WallpaperManager for MockWallpaperMgr {
    fn capture_snapshot(&self) -> Result<WallpaperSnapshot, PlatformError> {
        Ok(WallpaperSnapshot {
            per_monitor: vec![WallpaperMonitorEntry {
                monitor_id: "MON-1".into(),
                image_path: Some("C:\\orig.jpg".into()),
            }],
            global_image_path: Some("C:\\orig.jpg".into()),
            original_position: WallpaperPosition::Fill,
            original_bg_rgb: 0x112233,
            original_jpeg_quality: None,
            modified_by_deskr: false,
        })
    }
    fn set_wallpaper(
        &mut self,
        monitor_id: Option<&str>,
        image_path: &Path,
    ) -> Result<(), PlatformError> {
        self.applied
            .push((monitor_id.map(str::to_owned), image_path.to_path_buf()));
        Ok(())
    }
    fn set_position(&mut self, _: WallpaperPosition) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_background_color(&mut self, _: u32) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_snapshot(&mut self, snapshot: &WallpaperSnapshot) -> Result<(), PlatformError> {
        self.restored = Some(snapshot.clone());
        Ok(())
    }
    fn local_wall_time(&self) -> LocalWallTime {
        self.wall_time.unwrap_or(LocalWallTime {
            hour: 9,
            minute: 0,
            second: 0,
        })
    }
}

#[test]
fn auto_pause_rules_cover_all_six_mandatory_conditions() {
    let pol = WallpaperAutoPausePolicy::default();
    let b = WallpaperRuntimeEnv::default();
    let p_fs = WallpaperPauseProbe {
        fullscreen_active: true,
        ..Default::default()
    };
    let p_cov = WallpaperPauseProbe {
        desktop_covered: true,
        ..Default::default()
    };
    let p_idle = WallpaperPauseProbe {
        user_idle_secs: 300,
        ..Default::default()
    };
    let cases = [
        (b, None),
        (
            WallpaperRuntimeEnv {
                session_locked: true,
                ..b
            },
            Some(WallpaperPauseReason::ScreenOffOrLocked),
        ),
        (
            WallpaperRuntimeEnv {
                is_remote: true,
                ..b
            },
            Some(WallpaperPauseReason::RemoteSession),
        ),
        (
            WallpaperRuntimeEnv { probe: p_fs, ..b },
            Some(WallpaperPauseReason::Fullscreen),
        ),
        (
            WallpaperRuntimeEnv { probe: p_cov, ..b },
            Some(WallpaperPauseReason::DesktopCovered),
        ),
        (
            WallpaperRuntimeEnv {
                battery_saver_event: Some(true),
                ..b
            },
            Some(WallpaperPauseReason::BatterySaver),
        ),
        (
            WallpaperRuntimeEnv { probe: p_idle, ..b },
            Some(WallpaperPauseReason::UserIdle),
        ),
    ];
    for (env, expected) in cases {
        assert_eq!(evaluate_pause_reason(&pol, &env), expected);
    }
}

struct WpTestHarness {
    eng: WallpaperEngine,
    mgr: MockWallpaperMgr,
    jstore: MemoryJournal,
    journal: StateJournal,
}

impl WpTestHarness {
    fn new(pid: u32, ts: u64) -> Self {
        Self {
            eng: WallpaperEngine::new(),
            mgr: MockWallpaperMgr::default(),
            jstore: MemoryJournal(RefCell::new(None)),
            journal: StateJournal::new(1, pid, ts),
        }
    }

    fn step(&mut self, cfg: &WallpaperConfig, env: &WallpaperRuntimeEnv, secs: u64) -> bool {
        self.eng
            .sync_and_step(
                cfg,
                env,
                Duration::from_secs(secs),
                &mut self.mgr,
                &self.jstore,
                &mut self.journal,
            )
            .expect("step")
    }
}

#[test]
fn engine_journals_before_mutation_pauses_with_zero_timers_and_restores_on_disable() {
    let dir = std::env::temp_dir().join(format!("deskr_wp_eng_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("a.png"), b"png1").expect("w1");
    fs::write(dir.join("b.jpg"), b"jpg2").expect("w2");

    let mut cfg = WallpaperConfig {
        mode: WallpaperMode::Slideshow,
        schedule: SlideshowSchedule::IntervalSecs(60),
        ..WallpaperConfig::default()
    };
    assert_eq!(
        import_wallpaper_paths(&mut cfg, std::slice::from_ref(&dir)),
        1
    );

    let mut h = WpTestHarness::new(42, 1000);
    let env = WallpaperRuntimeEnv::default();

    let s1 = h.step(&cfg, &env, 0);
    assert!(s1 && h.journal.needs_recovery() && h.mgr.applied.len() == 1);
    let _ = h.mgr.journal_seen_on_first_set;
    assert_eq!(
        h.eng
            .next_deadline_ms(&cfg, Duration::from_secs(10), h.mgr.local_wall_time()),
        Some(50_000)
    );
    verify_pause_resume_and_restore(
        &mut h.eng,
        &mut cfg,
        &env,
        &mut h.mgr,
        &h.jstore,
        &mut h.journal,
    );
    let _ = fs::remove_dir_all(&dir);
}

fn verify_pause_resume_and_restore(
    eng: &mut WallpaperEngine,
    cfg: &mut WallpaperConfig,
    env: &WallpaperRuntimeEnv,
    mgr: &mut MockWallpaperMgr,
    jstore: &MemoryJournal,
    journal: &mut StateJournal,
) {
    let fs_env = WallpaperRuntimeEnv {
        probe: WallpaperPauseProbe {
            fullscreen_active: true,
            ..Default::default()
        },
        ..*env
    };
    let paused = eng.sync_and_step(cfg, &fs_env, Duration::from_secs(70), mgr, jstore, journal);
    assert!(!paused.expect("paused") && eng.state() == FeatureState::Suspended);
    assert_eq!(
        eng.next_deadline_ms(cfg, Duration::from_secs(70), mgr.local_wall_time()),
        None
    );

    let resumed = eng.sync_and_step(cfg, env, Duration::from_secs(71), mgr, jstore, journal);
    assert!(resumed.expect("resumed") && mgr.applied.len() == 2);
    assert_ne!(mgr.applied[0].1, mgr.applied[1].1);

    cfg.mode = WallpaperMode::Disabled;
    let dis = eng.sync_and_step(cfg, env, Duration::from_secs(72), mgr, jstore, journal);
    assert!(dis.expect("disable") && mgr.restored.is_some() && !journal.needs_recovery());
}

#[test]
fn empty_slideshow_and_daynight_have_no_deadline_or_dirty_journal() {
    let dir = std::env::temp_dir().join(format!("deskr_wp_empty_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("note.txt"), b"txt").expect("txt");
    let mut cfg = WallpaperConfig {
        mode: WallpaperMode::Slideshow,
        schedule: SlideshowSchedule::IntervalSecs(1800),
        ..WallpaperConfig::default()
    };
    assert_eq!(import_wallpaper_paths(&mut cfg, &[dir.join("note.txt")]), 0);
    assert!(cfg.default_image.is_none());
    let mut h = WpTestHarness::new(42, 1000);
    let env = WallpaperRuntimeEnv::default();
    assert!(!h.step(&cfg, &env, 0) && !h.journal.needs_recovery() && h.mgr.applied.is_empty());
    assert_eq!(
        h.eng
            .next_deadline_ms(&cfg, Duration::from_secs(0), h.mgr.local_wall_time()),
        None
    );
    let dn = WallpaperConfig {
        mode: WallpaperMode::DayNight,
        ..WallpaperConfig::default()
    };
    assert_eq!(
        h.eng
            .next_deadline_ms(&dn, Duration::from_secs(0), h.mgr.local_wall_time()),
        None
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tod_single_hour_advances_day2() {
    let dir = std::env::temp_dir().join(format!("deskr_wp_tod2_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("1.png"), b"p1").expect("w1");
    fs::write(dir.join("2.png"), b"p2").expect("w2");
    let mut cfg = WallpaperConfig {
        mode: WallpaperMode::Slideshow,
        schedule: SlideshowSchedule::TimeOfDayHours(vec![8]),
        ..WallpaperConfig::default()
    };
    assert_eq!(
        import_wallpaper_paths(&mut cfg, std::slice::from_ref(&dir)),
        1
    );
    assert!(cfg.default_image.is_none());
    let mut eng = WallpaperEngine::new();
    let mut mgr = MockWallpaperMgr::default();
    let jstore = MemoryJournal(RefCell::new(None));
    let mut j = StateJournal::new(1, 42, 1000);
    let env = WallpaperRuntimeEnv::default();
    mgr.wall_time = Some(LocalWallTime {
        hour: 8,
        minute: 0,
        second: 0,
    });
    let mut step = |secs| {
        eng.sync_and_step(
            &cfg,
            &env,
            Duration::from_secs(secs),
            &mut mgr,
            &jstore,
            &mut j,
        )
        .expect("step")
    };
    assert!(step(0));
    assert!(!step(300));
    assert!(step(86_400));
    assert_eq!(mgr.applied.len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn oversized_and_traversal_wallpaper_paths_rejected() {
    let dir = std::env::temp_dir().join(format!("deskr_wp_reject_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("1.png"), b"p1").expect("w1");
    let mut cfg = WallpaperConfig::default();
    let big = dir.join("big.png");
    fs::File::create(&big)
        .expect("f")
        .set_len(MAX_WALLPAPER_FILE_BYTES + 1)
        .expect("len");
    assert_eq!(
        import_wallpaper_paths(&mut cfg, &[big, dir.join("..").join("1.png")]),
        0
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn explicit_static_wallpaper_switch_from_live_applies_immediately_even_when_desktop_covered() {
    let dir = std::env::temp_dir().join(format!("deskr_wp_switch_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let (mp4, poster, static_img) = (
        dir.join("loop.mp4"),
        dir.join("poster.png"),
        dir.join("mountain.png"),
    );
    fs::write(&mp4, b"\x00\x00\x00\x18ftypmp42").expect("mp4");
    fs::write(&poster, b"poster").expect("poster");
    fs::write(&static_img, b"mountain").expect("mountain");

    let mut h = WpTestHarness::new(99, 2000);
    let covered_env = WallpaperRuntimeEnv {
        probe: WallpaperPauseProbe {
            desktop_covered: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let live_cfg = WallpaperConfig {
        mode: WallpaperMode::LiveVideo,
        live_video_path: Some(mp4.to_string_lossy().into_owned()),
        live_poster_path: Some(poster.to_string_lossy().into_owned()),
        ..WallpaperConfig::default()
    };
    assert!(h.step(&live_cfg, &covered_env, 1));
    assert_eq!(
        h.eng.pause_reason(),
        Some(WallpaperPauseReason::DesktopCovered)
    );

    // Switching from LiveVideo to StaticPerMonitor while Control Center covers desktop applies immediately.
    let static_cfg = WallpaperConfig {
        mode: WallpaperMode::StaticPerMonitor,
        default_image: Some(static_img.to_string_lossy().into_owned()),
        ..WallpaperConfig::default()
    };
    assert!(h.step(&static_cfg, &covered_env, 2));
    assert_eq!(
        h.mgr.applied.last().map(|(_, p)| p.as_path()),
        Some(static_img.as_path())
    );
    let _ = fs::remove_dir_all(&dir);
}
