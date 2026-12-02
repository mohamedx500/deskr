use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use deskr_core::{
    Config, CrashHistory, DesktopDocument, MotionConfig, SlideshowSchedule, SnapConfig,
    StateJournal, StoragePaths, WallpaperMode, WallpaperPosition, WallpaperSnapshot,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::wallpaper_engine::{WallpaperEngine, WallpaperPauseReason};
use deskr_platform::{
    CrashHistoryStore, DesktopHost, DesktopLifecycleEvent, IpcServer, JournalStore,
    MonitorWallpaperInfo, PendingIpcFrame, PlatformError, WallpaperManager, WallpaperPauseProbe,
    WallpaperQuery,
};

use crate::HostError;
use crate::cursor_sync::HostCursorRuntime;
use crate::event_loop::{FrameWaitHint, HostLoopDriver, step_host_once};
use crate::ipc_dispatch::HostRuntimeContext;
use crate::lifecycle_handlers::{HostLifecycleState, LifecycleSurfaceAdapter};
use crate::theme_sync::HostThemeRuntime;
use crate::wallpaper_sync::HostWallpaperRuntime;

#[derive(Default)]
struct EmptyIpcServer;
impl IpcServer for EmptyIpcServer {
    fn drain_frames(&mut self) -> Vec<PendingIpcFrame> {
        Vec::new()
    }
    fn broadcast_event_frame(&mut self, _: Vec<u8>) -> Result<(), PlatformError> {
        Ok(())
    }
}

struct IdleWpMgr {
    idle_secs: Arc<AtomicU64>,
    applied: Arc<Mutex<Vec<PathBuf>>>,
}
impl WallpaperQuery for IdleWpMgr {
    fn query_monitor_wallpapers(&self) -> Result<Vec<MonitorWallpaperInfo>, PlatformError> {
        Ok(Vec::new())
    }
}
impl WallpaperManager for IdleWpMgr {
    fn capture_snapshot(&self) -> Result<WallpaperSnapshot, PlatformError> {
        Ok(WallpaperSnapshot::default())
    }
    fn set_wallpaper(&mut self, _: Option<&str>, p: &Path) -> Result<(), PlatformError> {
        self.applied.lock().expect("lock").push(p.to_path_buf());
        Ok(())
    }
    fn set_position(&mut self, _: WallpaperPosition) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_background_color(&mut self, _: u32) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_snapshot(&mut self, _: &WallpaperSnapshot) -> Result<(), PlatformError> {
        Ok(())
    }
    fn probe_pause_state(&self) -> WallpaperPauseProbe {
        WallpaperPauseProbe {
            user_idle_secs: self.idle_secs.load(Ordering::Relaxed),
            ..Default::default()
        }
    }
}

struct IdleDriver {
    events: Vec<DesktopLifecycleEvent>,
    armed: Arc<AtomicBool>,
}
impl HostLoopDriver for IdleDriver {
    fn pump_messages(&mut self) {}
    fn drain_lifecycle_events(&mut self) -> Vec<DesktopLifecycleEvent> {
        std::mem::take(&mut self.events)
    }
    fn wait_for_events(&mut self, _: Option<u32>) -> Result<(), HostError> {
        Ok(())
    }
    fn set_user_idle_input_wakeup(&mut self, armed: bool) {
        self.armed.store(armed, Ordering::Relaxed);
    }
}

struct StubHost;
impl DesktopHost for StubHost {
    fn backend_name(&self) -> &'static str {
        "stub"
    }
    fn register_box_surface(&mut self, _: deskr_core::BoxId) -> Result<(), PlatformError> {
        Ok(())
    }
}
struct StubAdapter;
impl LifecycleSurfaceAdapter for StubAdapter {
    fn detect_hierarchy(&self) -> Result<deskr_platform::DesktopHierarchyInfo, PlatformError> {
        Err(PlatformError::Unsupported("stub"))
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

fn idle_test_ctx(
    dir: &Path,
    img: &Path,
    idle_secs: Arc<AtomicU64>,
    applied: Arc<Mutex<Vec<PathBuf>>>,
) -> HostRuntimeContext {
    let mut cfg = Config::default();
    cfg.wallpaper.mode = WallpaperMode::Slideshow;
    cfg.wallpaper.schedule = SlideshowSchedule::IntervalSecs(120);
    cfg.wallpaper.imported_images = vec![img.to_string_lossy().into_owned()];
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
            manager: Some(Box::new(IdleWpMgr { idle_secs, applied })),
            default_pictures_dir: None,
            dirty: true,
            next_deadline_ms: None,
        },
        cursors: HostCursorRuntime::default(),
        themes: HostThemeRuntime::default(),
        widgets: crate::widget_sync::HostWidgetRuntime::default(),
        catalog: crate::catalog_sync::HostCatalogRuntime::default(),
    }
}

fn run_idle_step(
    ctx: &mut HostRuntimeContext,
    lc: &mut HostLifecycleState,
    drv: &mut IdleDriver,
    jstore: &MemJournal,
    journal: &mut StateJournal,
    cstore: &MemCrashes,
    now_epoch: u64,
) {
    let mut adapter = StubAdapter;
    let mut host = StubHost;
    let mut srv = EmptyIpcServer;
    step_host_once(
        ctx,
        lc,
        drv,
        &mut adapter,
        &mut srv,
        &mut host,
        jstore,
        journal,
        cstore,
        None,
        &SnapConfig::default(),
        Instant::now(),
        now_epoch,
    )
    .expect("step");
}

#[test]
fn user_idle_arms_input_wakeup_and_user_activity_resumed_unpauses() {
    let dir = std::env::temp_dir().join(format!("deskr_host_idle_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let img = dir.join("1.png");
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(&img, b"png").expect("w");

    let idle_secs = Arc::new(AtomicU64::new(300));
    let applied = Arc::new(Mutex::new(Vec::new()));
    let armed = Arc::new(AtomicBool::new(false));
    let mut ctx = idle_test_ctx(&dir, &img, Arc::clone(&idle_secs), Arc::clone(&applied));
    let mut lc = HostLifecycleState::default();
    let mut drv = IdleDriver {
        events: Vec::new(),
        armed: Arc::clone(&armed),
    };
    let jstore = MemJournal(RefCell::new(None));
    let cstore = MemCrashes(RefCell::new(CrashHistory::new()));
    let mut journal = StateJournal::new(1, 7, 100);

    run_idle_step(
        &mut ctx,
        &mut lc,
        &mut drv,
        &jstore,
        &mut journal,
        &cstore,
        100,
    );
    assert_eq!(
        ctx.wallpaper.engine.pause_reason(),
        Some(WallpaperPauseReason::UserIdle)
    );
    assert!(armed.load(Ordering::Relaxed));
    assert_eq!(ctx.wallpaper.next_deadline_ms, None);

    idle_secs.store(0, Ordering::Relaxed);
    drv.events.push(DesktopLifecycleEvent::UserActivityResumed);
    run_idle_step(
        &mut ctx,
        &mut lc,
        &mut drv,
        &jstore,
        &mut journal,
        &cstore,
        101,
    );
    assert_eq!(ctx.wallpaper.engine.pause_reason(), None);
    assert!(!armed.load(Ordering::Relaxed));
    assert_eq!(applied.lock().expect("lock").len(), 1);
    assert_eq!(ctx.wallpaper.next_deadline_ms, Some(120_000));
    let _ = fs::remove_dir_all(&dir);
}
