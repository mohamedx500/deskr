use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deskr_core::{
    Config, DesktopDocument, MotionConfig, PersonalizationConfig, PersonalizationSnapshot,
    StateJournal, StoragePaths, TaskbarAlignment, ThemeMode,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::{JournalStore, PersonalizationManager, PlatformError};

use super::*;
use crate::cursor_sync::HostCursorRuntime;
use crate::event_loop::FrameWaitHint;
use crate::wallpaper_sync::HostWallpaperRuntime;

#[derive(Clone, Default)]
struct PersLog {
    applied: Arc<Mutex<Vec<PersonalizationConfig>>>,
    restored: Arc<Mutex<usize>>,
}

struct FakePersMgr(PersLog);

impl PersonalizationManager for FakePersMgr {
    fn capture_snapshot(&self) -> Result<PersonalizationSnapshot, PlatformError> {
        Ok(PersonalizationSnapshot {
            original_taskbar_al: Some(1),
            original_auto_hide: Some(false),
            original_transparency: Some(1),
            original_icon_size: Some(48),
            ..PersonalizationSnapshot::default()
        })
    }
    fn apply_personalization(&mut self, cfg: &PersonalizationConfig) -> Result<(), PlatformError> {
        self.0.applied.lock().expect("lock").push(cfg.clone());
        Ok(())
    }
    fn restore_snapshot(&mut self, _: &PersonalizationSnapshot) -> Result<(), PlatformError> {
        *self.0.restored.lock().expect("lock") += 1;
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

fn make_ctx(dir: &Path, log: PersLog) -> HostRuntimeContext {
    let mut cfg = Config::default();
    cfg.appearance.theme_mode = ThemeMode::Light;
    HostRuntimeContext {
        host_pid: 9,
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
        wallpaper: HostWallpaperRuntime::default(),
        cursors: HostCursorRuntime::default(),
        themes: HostThemeRuntime {
            engine: ThemeEngine::new(),
            manager: Some(Box::new(FakePersMgr(log))),
            dirty: false,
            ..HostThemeRuntime::default()
        },
        widgets: crate::widget_sync::HostWidgetRuntime::default(),
        catalog: crate::catalog_sync::HostCatalogRuntime::default(),
    }
}

#[test]
fn host_theme_ipc_and_personalization_sync_restore_roundtrip() {
    let dir = std::env::temp_dir().join(format!("deskr_host_th_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let log = PersLog::default();
    let mut ctx = make_ctx(&dir, log.clone());
    let jstore = MemJournal(RefCell::new(None));
    let mut journal = StateJournal::new(1, 9, 100);

    assert!(matches!(
        try_handle_theme_ipc(&mut ctx, &IpcRequest::GetThemeStatus, Duration::from_secs(1)),
        Some(IpcResponse::ThemeStatus(st)) if st.available_themes.len() >= 3
    ));
    assert!(matches!(
        try_handle_theme_ipc(
            &mut ctx,
            &IpcRequest::ApplyTheme {
                theme_id: "slate_dark".into()
            },
            Duration::from_secs(2)
        ),
        Some(IpcResponse::ThemeStatus(st)) if st.active_theme_id.as_deref() == Some("slate_dark") && st.can_revert
    ));
    assert!(matches!(
        try_handle_theme_ipc(
            &mut ctx,
            &IpcRequest::ExportThemeBundle {
                out_path: String::new()
            },
            Duration::from_secs(3)
        ),
        Some(IpcResponse::ThemeExported { .. })
    ));

    ctx.config.themes.personalization.enabled = true;
    ctx.config.themes.personalization.taskbar_alignment = Some(TaskbarAlignment::Left);
    ctx.themes.dirty = true;
    sync_host_personalization(&mut ctx, &jstore, &mut journal);
    assert_eq!(log.applied.lock().expect("lock").len(), 1);
    assert!(journal.needs_recovery());

    restore_host_personalization(&mut ctx, &jstore, &mut journal);
    assert_eq!(*log.restored.lock().expect("lock"), 1);
    assert!(!journal.needs_recovery());
    assert!(matches!(
        try_handle_theme_ipc(&mut ctx, &IpcRequest::RevertTheme, Duration::from_secs(4)),
        Some(IpcResponse::ThemeStatus(st)) if !st.can_revert
    ));
    assert_eq!(ctx.config.appearance.theme_mode, ThemeMode::Light);
    let _ = fs::remove_dir_all(&dir);
}
