use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use deskr_core::{
    Config, CrashHistory, DesktopDocument, JournalRecovery, MotionConfig, StateJournal,
    StoragePaths,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_platform::{
    AutostartManager, CrashHistoryStore, DesktopHost, JournalStore, PlatformError,
};

use crate::event_loop::FrameWaitHint;
use crate::ipc_dispatch::HostRuntimeContext;

pub struct MemAutostart(pub Arc<Mutex<BTreeMap<String, String>>>);

impl AutostartManager for MemAutostart {
    fn read_run_entry(&self, name: &str) -> Result<Option<String>, PlatformError> {
        Ok(self.0.lock().ok().and_then(|m| m.get(name).cloned()))
    }

    fn write_run_entry(&self, name: &str, command: Option<&str>) -> Result<(), PlatformError> {
        if let Ok(mut m) = self.0.lock() {
            match command {
                Some(cmd) => {
                    m.insert(name.to_owned(), cmd.to_owned());
                }
                None => {
                    m.remove(name);
                }
            }
        }
        Ok(())
    }
}

pub struct DummyHost;
impl DesktopHost for DummyHost {
    fn backend_name(&self) -> &'static str {
        "dummy"
    }
    fn register_box_surface(&mut self, _box_id: deskr_core::BoxId) -> Result<(), PlatformError> {
        Ok(())
    }
    fn set_desktop_icons_visible(&mut self, _visible: bool) -> Result<(), PlatformError> {
        Ok(())
    }
}

pub struct MemJournal(pub RefCell<Option<StateJournal>>);
impl JournalStore for MemJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = Some(journal.clone());
        Ok(())
    }
    fn mark_clean(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_defaults(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        Ok(match self.0.borrow().clone() {
            Some(j) => JournalRecovery::Loaded(j),
            None => JournalRecovery::Missing,
        })
    }
}

pub struct MemCrashes(pub RefCell<CrashHistory>);
impl CrashHistoryStore for MemCrashes {
    fn load_recoverable(&self) -> Result<CrashHistory, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, history: &CrashHistory) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = history.clone();
        Ok(())
    }
}

pub fn ctx_with_autostart(map: Arc<Mutex<BTreeMap<String, String>>>) -> HostRuntimeContext {
    HostRuntimeContext {
        host_pid: 100,
        safe_mode: false,
        safe_mode_reason: None,
        recent_crash_count: 0,
        paths: StoragePaths::from_root(PathBuf::from("."), false),
        config: Config::default(),
        motion: MotionConfig::default(),
        doc: DesktopDocument::new(8),
        store: None,
        persistence: DebouncedPersistence::default(),
        desktop_icons_hidden: false,
        boxes_visible: true,
        shutdown_requested: false,
        last_config_error: None,
        last_motion_error: None,
        last_store_notice: None,
        os_build: "Windows 11 26300".into(),
        log_level_handle: None,
        dump_file_count: 0,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: Vec::new(),
        autostart_entry_name: "deskr".into(),
        autostart_command: Some("\"C:\\deskr.exe\" --host".into()),
        autostart_mgr: Some(Box::new(MemAutostart(map))),
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper: crate::wallpaper_sync::HostWallpaperRuntime::default(),
        cursors: crate::cursor_sync::HostCursorRuntime::default(),
        themes: crate::theme_sync::HostThemeRuntime::default(),
        widgets: crate::widget_sync::HostWidgetRuntime::default(),
        catalog: crate::catalog_sync::HostCatalogRuntime::default(),
    }
}
