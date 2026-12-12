//! Host context, wallpaper runtime, and cursor runtime initialization helpers for `host_runtime`.
#![cfg(windows)]

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use deskr_core::{Config, DesktopDocument, MotionConfig, StoragePaths};
use deskr_features::logging::LogLevelHandle;
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::store::RedbStore;
use deskr_host::{
    FrameWaitHint, HostCatalogRuntime, HostCursorRuntime, HostRuntimeContext, HostThemeRuntime,
    HostWallpaperRuntime, SelfHealReport,
};
use deskr_ipc::IpcEvent;
use deskr_platform::{DirectoryScanner, KnownFolder};
use deskr_platform_windows::autostart::WindowsAutostartManager;
use deskr_platform_windows::catalog_winhttp::WindowsCatalogDownloader;
use deskr_platform_windows::crash_dump::count_local_dump_files;
use deskr_platform_windows::cursor_manager::WindowsCursorManager;
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::personalization_manager::WindowsPersonalizationManager;
use deskr_platform_windows::wallpaper_manager::WindowsWallpaperManager;

pub(crate) struct LoadedHostState {
    pub(crate) config: Config,
    pub(crate) last_config_error: Option<String>,
    pub(crate) store: Option<RedbStore>,
    pub(crate) doc: DesktopDocument,
    pub(crate) last_store_notice: Option<String>,
}

pub(crate) fn load_config_and_doc(paths: &StoragePaths) -> LoadedHostState {
    let mut last_config_error = None;
    let config = match fs::read_to_string(&paths.config_toml) {
        Ok(raw) => match Config::parse_and_validate(&raw) {
            Ok(c) => c,
            Err(e) => {
                last_config_error = Some(e.to_string());
                Config::default()
            }
        },
        Err(_) => Config::default(),
    };
    let mut last_store_notice = None;
    let (store, doc) = match RedbStore::open_or_create(&paths.store_db) {
        Ok(s) => {
            let d = s
                .load_document(config.boxes.max_auto_snapshots)
                .unwrap_or_else(|e| {
                    last_store_notice = Some(e.to_string());
                    DesktopDocument::new(config.boxes.max_auto_snapshots)
                });
            (Some(s), d)
        }
        Err(e) => {
            last_store_notice = Some(e.to_string());
            (None, DesktopDocument::new(config.boxes.max_auto_snapshots))
        }
    };
    LoadedHostState {
        config,
        last_config_error,
        store,
        doc,
        last_store_notice,
    }
}

struct RuntimeSubsystems {
    persistence: DebouncedPersistence,
    wallpaper: HostWallpaperRuntime,
    cursors: HostCursorRuntime,
    themes: HostThemeRuntime,
    widgets: deskr_host::HostWidgetRuntime,
    catalog: HostCatalogRuntime,
}

fn build_runtime_subsystems(config: &Config) -> RuntimeSubsystems {
    RuntimeSubsystems {
        persistence: DebouncedPersistence::new(Duration::from_secs(
            config.performance.persistence_debounce_secs,
        )),
        wallpaper: build_wallpaper_runtime(config),
        cursors: build_cursor_runtime(config),
        themes: build_theme_runtime(config),
        widgets: deskr_host::HostWidgetRuntime {
            dirty: config.widgets.enabled,
            ..Default::default()
        },
        catalog: HostCatalogRuntime {
            tracker: Default::default(),
            downloader: Some(Arc::new(WindowsCatalogDownloader)),
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_host_context(
    pid: u32,
    heal: &SelfHealReport,
    paths: &StoragePaths,
    loaded: LoadedHostState,
    hide_icons: bool,
    os_build: String,
    log_level_handle: Option<LogLevelHandle>,
) -> HostRuntimeContext {
    let motion = read_motion_or_default(&paths.motion_toml);
    let sub = build_runtime_subsystems(&loaded.config);
    HostRuntimeContext {
        host_pid: pid,
        safe_mode: heal.safe_mode_active,
        safe_mode_reason: heal.safe_mode_reason.clone(),
        recent_crash_count: heal.recent_crash_count,
        dump_file_count: count_local_dump_files(&paths.logs_dir),
        paths: paths.clone(),
        persistence: sub.persistence,
        config: loaded.config,
        motion,
        doc: loaded.doc,
        store: loaded.store,
        desktop_icons_hidden: hide_icons,
        boxes_visible: true,
        shutdown_requested: false,
        last_config_error: loaded.last_config_error,
        last_motion_error: None,
        last_store_notice: loaded.last_store_notice,
        os_build,
        log_level_handle,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: heal
            .safe_mode_active
            .then_some(IpcEvent::SafeModeEntered {
                crash_count: heal.recent_crash_count,
            })
            .into_iter()
            .collect(),
        autostart_entry_name: WindowsAutostartManager::default_entry_name().to_owned(),
        autostart_command: WindowsAutostartManager::current_host_command().ok(),
        autostart_mgr: Some(Box::new(active_windows_autostart_manager())),
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper: sub.wallpaper,
        cursors: sub.cursors,
        themes: sub.themes,
        widgets: sub.widgets,
        catalog: sub.catalog,
    }
}

fn read_motion_or_default(path: &std::path::Path) -> MotionConfig {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| MotionConfig::parse_and_validate(&raw).ok())
        .unwrap_or_default()
}

fn build_wallpaper_runtime(config: &Config) -> HostWallpaperRuntime {
    HostWallpaperRuntime {
        engine: Default::default(),
        manager: (!crate::host_adapter::is_headless_test_desktop()).then(|| {
            Box::new(WindowsWallpaperManager) as Box<dyn deskr_platform::WallpaperManager>
        }),
        default_pictures_dir: WindowsFilesystem.known_folder(KnownFolder::Pictures).ok(),
        dirty: config.wallpaper.mode != deskr_core::WallpaperMode::Disabled,
        next_deadline_ms: None,
    }
}

pub(crate) fn active_windows_autostart_manager() -> WindowsAutostartManager {
    if crate::host_adapter::is_headless_test_desktop() {
        WindowsAutostartManager::with_subkey(format!(
            r"Software\deskr_test_autostart_{}",
            std::process::id()
        ))
    } else {
        WindowsAutostartManager::new()
    }
}

pub(crate) fn active_windows_cursor_manager() -> WindowsCursorManager {
    if crate::host_adapter::is_headless_test_desktop() {
        WindowsCursorManager::with_test_subkey(format!(
            r"Software\deskr_test_cursors_{}",
            std::process::id()
        ))
    } else {
        WindowsCursorManager::new()
    }
}

fn build_cursor_runtime(config: &Config) -> HostCursorRuntime {
    HostCursorRuntime {
        engine: Default::default(),
        manager: Some(Box::new(active_windows_cursor_manager())),
        dirty: config.cursors.enabled,
    }
}

pub(crate) fn active_windows_personalization_manager() -> WindowsPersonalizationManager {
    if crate::host_adapter::is_headless_test_desktop() {
        WindowsPersonalizationManager::with_test_subkey(format!(
            r"Software\deskr_test_pers_{}",
            std::process::id()
        ))
    } else {
        WindowsPersonalizationManager::new()
    }
}

fn build_theme_runtime(config: &Config) -> HostThemeRuntime {
    HostThemeRuntime {
        engine: Default::default(),
        manager: Some(Box::new(active_windows_personalization_manager())),
        dirty: config.themes.personalization.enabled,
        ..HostThemeRuntime::default()
    }
}
