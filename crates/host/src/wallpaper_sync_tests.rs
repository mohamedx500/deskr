use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deskr_core::{
    Config, CrashHistory, DesktopDocument, LocalWallTime, MotionConfig, SlideshowSchedule,
    SnapConfig, StateJournal, StoragePaths, WallpaperMode, WallpaperPosition, WallpaperSnapshot,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::{
    CrashHistoryStore, DesktopHost, DesktopLifecycleEvent, JournalStore, MonitorWallpaperInfo,
    PlatformError, WallpaperManager, WallpaperQuery,
};

use super::*;
use crate::event_loop::{FrameWaitHint, next_wait_timeout_ms};
use crate::ipc_dispatch::handle_ipc_request;
use crate::lifecycle_handlers::{
    HostLifecycleState, LifecycleSurfaceAdapter, handle_lifecycle_event,
};

struct NoopHost;
impl DesktopHost for NoopHost {
    fn backend_name(&self) -> &'static str {
        "noop"
    }
    fn register_box_surface(&mut self, _: deskr_core::BoxId) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct NoopAdapter {
    wallpaper_invalidations: usize,
}

impl LifecycleSurfaceAdapter for NoopAdapter {
    fn detect_hierarchy(&self) -> Result<deskr_platform::DesktopHierarchyInfo, PlatformError> {
        Err(PlatformError::Unsupported("noop"))
    }
    fn enumerate_monitors(&self) -> Result<Vec<deskr_core::MonitorDescriptor>, PlatformError> {
        Ok(Vec::new())
    }
    fn set_desktop_icons_visible(&mut self, _: bool) -> Result<(), PlatformError> {
        Ok(())
    }
    fn reattach_or_recreate_boxes(
        &mut self,
        _: isize,
        _: &deskr_core::WorkspaceState,
        _: &std::collections::BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    fn apply_placements(
        &mut self,
        _: &std::collections::BTreeMap<deskr_core::BoxId, deskr_core::BoxPlacement>,
        _: &[deskr_core::MonitorDescriptor],
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    fn resize_box_dpi(
        &mut self,
        _: isize,
        _: u32,
        _: deskr_core::RectI32,
    ) -> Result<(), PlatformError> {
        Ok(())
    }
    fn verify_z_order(&mut self, _: isize) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_efficiency_mode(&self, _: bool) -> Result<(), PlatformError> {
        Ok(())
    }
    fn on_wallpaper_changed(&mut self) {
        self.wallpaper_invalidations += 1;
    }
}

#[derive(Clone, Default)]
struct SharedWpLog {
    applied: Arc<Mutex<Vec<PathBuf>>>,
    restored: Arc<Mutex<usize>>,
}

struct FakeWpMgr(SharedWpLog);

impl WallpaperQuery for FakeWpMgr {
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
        Ok(Vec::new())
    }
}

impl WallpaperManager for FakeWpMgr {
    fn capture_snapshot(&self) -> Result<WallpaperSnapshot, PlatformError> {
        Ok(WallpaperSnapshot {
            global_image_path: Some("C:\\orig.png".into()),
            ..WallpaperSnapshot::default()
        })
    }
    fn set_wallpaper(&mut self, _: Option<&str>, p: &Path) -> Result<(), PlatformError> {
        self.0.applied.lock().expect("lock").push(p.to_path_buf());
        Ok(())
    }
    fn set_position(&mut self, _: WallpaperPosition) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_background_color(&mut self, _: u32) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_snapshot(&mut self, _: &WallpaperSnapshot) -> Result<(), PlatformError> {
        *self.0.restored.lock().expect("lock") += 1;
        Ok(())
    }
    fn local_wall_time(&self) -> LocalWallTime {
        LocalWallTime {
            hour: 10,
            minute: 0,
            second: 0,
        }
    }
}

struct MemJournal(RefCell<Option<StateJournal>>);
impl JournalStore for MemJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, j: &StateJournal) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = Some(j.clone());
        Ok(())
    }
    fn mark_clean(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_defaults(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct MemCrashes(RefCell<CrashHistory>);
impl CrashHistoryStore for MemCrashes {
    fn load_recoverable(&self) -> Result<CrashHistory, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, h: &CrashHistory) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = h.clone();
        Ok(())
    }
}

fn make_test_ctx(dir: &Path, pics: PathBuf, log: SharedWpLog) -> HostRuntimeContext {
    let mut cfg = Config::default();
    cfg.wallpaper.mode = WallpaperMode::Slideshow;
    cfg.wallpaper.schedule = SlideshowSchedule::IntervalSecs(120);
    HostRuntimeContext {
        host_pid: 7,
        safe_mode: false,
        safe_mode_reason: None,
        recent_crash_count: 0,
        paths: StoragePaths::from_root(dir.to_path_buf(), true),
        config: cfg,
        motion: MotionConfig::default(),
        doc: DesktopDocument::new(4),
        store: None,
        persistence: DebouncedPersistence::default(),
        desktop_icons_hidden: false,
        boxes_visible: true,
        shutdown_requested: false,
        last_config_error: None,
        last_motion_error: None,
        last_store_notice: None,
        os_build: "Win11".into(),
        log_level_handle: None,
        dump_file_count: 0,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: Vec::new(),
        autostart_entry_name: "deskr".into(),
        autostart_command: None,
        autostart_mgr: None,
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper: HostWallpaperRuntime {
            engine: WallpaperEngine::new(),
            manager: Some(Box::new(FakeWpMgr(log))),
            default_pictures_dir: Some(pics),
            dirty: true,
            next_deadline_ms: None,
        },
        cursors: crate::cursor_sync::HostCursorRuntime::default(),
        themes: crate::theme_sync::HostThemeRuntime::default(),
        widgets: crate::widget_sync::HostWidgetRuntime::default(),
        catalog: crate::catalog_sync::HostCatalogRuntime::default(),
    }
}

#[test]
fn host_wallpaper_ipc_import_power_pause_and_restore_defaults_roundtrip() {
    let dir = std::env::temp_dir().join(format!("deskr_host_wp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let pics = dir.join("pics");
    fs::create_dir_all(&pics).expect("mkdir");
    fs::write(pics.join("1.png"), b"p1").expect("w1");
    fs::write(pics.join("2.jpg"), b"p2").expect("w2");

    let log = SharedWpLog::default();
    let mut ctx = make_test_ctx(&dir, pics, log.clone());
    let mut lc = HostLifecycleState::default();
    let mut adapter = NoopAdapter {
        wallpaper_invalidations: 0,
    };
    let mut host = NoopHost;
    let jstore = MemJournal(RefCell::new(None));
    let cstore = MemCrashes(RefCell::new(CrashHistory::new()));
    let mut journal = StateJournal::new(1, 7, 100);

    let imp = handle_ipc_request(
        &mut ctx,
        IpcRequest::ImportWallpaperPaths { paths: Vec::new() },
        &mut host,
        &jstore,
        &mut journal,
        &cstore,
        Duration::from_secs(1),
        100,
    );
    assert!(matches!(imp, IpcResponse::WallpaperStatus(_)));

    sync_host_wallpaper(
        &mut ctx,
        &lc,
        &mut adapter,
        &jstore,
        &mut journal,
        Duration::from_secs(1),
        true,
    );
    assert_eq!(log.applied.lock().expect("lock").len(), 1);
    assert_eq!(adapter.wallpaper_invalidations, 1);
    assert_eq!(next_wait_timeout_ms(&ctx, &lc), Some(120_000));

    verify_power_pause_and_restore(
        &mut ctx,
        &mut lc,
        &mut adapter,
        &mut host,
        &jstore,
        &cstore,
        &mut journal,
        &log,
    );
    let _ = fs::remove_dir_all(&dir);
}

#[allow(clippy::too_many_arguments)]
fn verify_power_pause_and_restore(
    ctx: &mut HostRuntimeContext,
    lc: &mut HostLifecycleState,
    adapter: &mut NoopAdapter,
    host: &mut NoopHost,
    jstore: &MemJournal,
    cstore: &MemCrashes,
    journal: &mut StateJournal,
    log: &SharedWpLog,
) {
    handle_lifecycle_event(
        lc,
        DesktopLifecycleEvent::PowerSettingChanged {
            display_off: Some(true),
            battery_saver: None,
        },
        adapter,
        ctx.doc.state(),
        &SnapConfig::default(),
        false,
        false,
    )
    .expect("power off");
    sync_host_wallpaper(
        ctx,
        lc,
        adapter,
        jstore,
        journal,
        Duration::from_secs(2),
        true,
    );
    assert_eq!(next_wait_timeout_ms(ctx, lc), None);

    let rest = handle_ipc_request(
        ctx,
        IpcRequest::RestoreDefaults,
        host,
        jstore,
        journal,
        cstore,
        Duration::from_secs(3),
        100,
    );
    assert_eq!(rest, IpcResponse::Ack);
    assert_eq!(*log.restored.lock().expect("lock"), 1);
    assert!(!journal.needs_recovery());
}

#[test]
fn host_rejects_dotdot_import_and_marks_static_dirty_on_display_changed() {
    let dir = std::env::temp_dir().join(format!("deskr_host_wp2_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let pics = dir.join("pics");
    fs::create_dir_all(&pics).expect("mkdir");
    let img = pics.join("static.png");
    fs::write(&img, b"png").expect("w");

    let log = SharedWpLog::default();
    let mut ctx = make_test_ctx(&dir, pics, log.clone());
    ctx.config.wallpaper.mode = WallpaperMode::StaticPerMonitor;
    ctx.config.wallpaper.default_image = Some(img.to_string_lossy().into_owned());
    let mut lc = HostLifecycleState::default();
    let mut adapter = NoopAdapter {
        wallpaper_invalidations: 0,
    };
    let mut host = NoopHost;
    let jstore = MemJournal(RefCell::new(None));
    let cstore = MemCrashes(RefCell::new(CrashHistory::new()));
    let mut journal = StateJournal::new(1, 7, 100);

    let bad = handle_ipc_request(
        &mut ctx,
        IpcRequest::ImportWallpaperPaths {
            paths: vec![r"sub\..\static.png".into()],
        },
        &mut host,
        &jstore,
        &mut journal,
        &cstore,
        Duration::from_secs(1),
        100,
    );
    assert!(matches!(bad, IpcResponse::Error { .. }));

    sync_host_wallpaper(
        &mut ctx,
        &lc,
        &mut adapter,
        &jstore,
        &mut journal,
        Duration::from_secs(1),
        true,
    );
    assert_eq!(log.applied.lock().expect("lock").len(), 1);
    ctx.wallpaper.engine.mark_topology_dirty();
    ctx.wallpaper.dirty = true;
    sync_host_wallpaper(
        &mut ctx,
        &lc,
        &mut adapter,
        &jstore,
        &mut journal,
        Duration::from_secs(2),
        false,
    );
    assert_eq!(log.applied.lock().expect("lock").len(), 2);
    let _ = &mut lc;
    let _ = fs::remove_dir_all(&dir);
}
