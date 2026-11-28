//! Windows resident `--host` runtime wiring single-instance, `--guard`, IPC, and event loop.
#![cfg(windows)]

use std::fs;
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_core::brand::{guard_clean_event_name, mutex_name};
use deskr_core::{Config, DesktopDocument, MotionConfig, SnapConfig, StoragePaths};
use deskr_features::logging::LogLevelHandle;
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::store::RedbStore;
use deskr_host::guard_process::{GuardSpawnSpec, build_guard_args};
use deskr_host::{
    FrameWaitHint, HostError, HostLifecycleState, HostLoopDriver, HostRuntimeContext,
    HostWallpaperRuntime, begin_session, end_session, run_host_event_loop,
    startup_self_heal_with_crashes,
};
use deskr_ipc::{ClientMode, IpcEvent, IpcRequest, user_pipe_name};
use deskr_platform::{
    DesktopLifecycleEvent, DirectoryScanner, JsonCrashHistoryStore, KnownFolder,
    SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::autostart::WindowsAutostartManager;
use deskr_platform_windows::crash_dump::{count_local_dump_files, install_minidump_handler};
use deskr_platform_windows::desktop_attach::{
    DesktopChildProcess, ensure_default_desktop_on_current_thread, spawn_on_default_desktop,
};
use deskr_platform_windows::desktop_session::{HostWakeupSignal, WaitOutcome};
use deskr_platform_windows::desktop_window::pump_pending_messages;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::ipc_server::WindowsIpcServer;
use deskr_platform_windows::journal_store::WindowsJournalStore;
use deskr_platform_windows::lifecycle_monitor::LifecycleMonitor;
use deskr_platform_windows::ole_drag_drop::OleStaGuard;
use deskr_platform_windows::security::{NamedCleanExitEvent, WindowsSystemMetadata};
use deskr_platform_windows::single_instance::WindowsSingleInstanceLock;
use deskr_platform_windows::wallpaper_manager::WindowsWallpaperManager;

use crate::crash_hook::{init_logging, resolve_storage_paths};

struct WindowsLoopDriver {
    monitor: LifecycleMonitor,
    window_events_rx: mpsc::Receiver<DesktopLifecycleEvent>,
    wakeup: HostWakeupSignal,
}

impl HostLoopDriver for WindowsLoopDriver {
    fn pump_messages(&mut self) {
        pump_pending_messages();
    }

    fn drain_lifecycle_events(&mut self) -> Vec<DesktopLifecycleEvent> {
        let mut events = self.monitor.drain_events();
        events.extend(self.window_events_rx.try_iter());
        events
    }

    fn wait_for_events(&mut self, timeout_ms: Option<u32>) -> Result<(), HostError> {
        let _outcome: WaitOutcome = self.wakeup.wait(timeout_ms.unwrap_or(u32::MAX))?;
        Ok(())
    }
}

struct LoadedHostState {
    config: Config,
    last_config_error: Option<String>,
    store: Option<RedbStore>,
    doc: DesktopDocument,
    last_store_notice: Option<String>,
}

fn load_config_and_doc(paths: &StoragePaths) -> LoadedHostState {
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

/// Runs the full Windows resident `--host` lifecycle until clean shutdown.
pub fn run_resident_host() -> anyhow::Result<()> {
    let paths = resolve_storage_paths();
    let loaded = load_config_and_doc(&paths);
    let log_level_handle = init_logging(&paths, &loaded.config.logging);
    install_minidump_handler(&paths.logs_dir);

    let meta = WindowsSystemMetadata;
    let sid = meta.current_user_sid()?;
    let SingleInstanceOutcome::Acquired(_mutex_guard) =
        WindowsSingleInstanceLock.try_acquire(&mutex_name(&sid))?
    else {
        if let Ok(mut client) = WindowsIpcClient::connect_default(ClientMode::Cli, 1500) {
            let _ = client.request(IpcRequest::Ping);
        }
        return Ok(());
    };
    run_resident_host_with_lock(
        &paths,
        &sid,
        meta.os_build_string(),
        loaded,
        log_level_handle,
    )
}

fn derive_session_id(now_since_epoch: Duration, pid: u32) -> u64 {
    let nanos =
        u64::try_from(now_since_epoch.as_nanos()).unwrap_or(now_since_epoch.as_millis() as u64);
    let id = (nanos & !0xFFFF) ^ u64::from(pid);
    if id == 0 { 1 } else { id }
}

fn run_resident_host_with_lock(
    paths: &StoragePaths,
    sid: &str,
    os_build: String,
    loaded: LoadedHostState,
    log_level_handle: Option<LogLevelHandle>,
) -> anyhow::Result<()> {
    let _desk = ensure_default_desktop_on_current_thread().ok();
    let journal_store = WindowsJournalStore::new(&paths.journal_json);
    let crash_store = JsonCrashHistoryStore::new(&paths.crash_history_json);
    let now_dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|_| Duration::from_secs(1));
    let now_secs = now_dur.as_secs().max(1);
    let heal = startup_self_heal_with_crashes(
        &journal_store,
        &crash_store,
        now_secs,
        loaded.config.general.safe_mode_window_secs,
        loaded.config.general.safe_mode_crash_threshold,
    )?;

    let pid = std::process::id();
    let session_id = derive_session_id(now_dur, pid);
    let hide_icons = loaded.config.general.hide_desktop_icons && !heal.safe_mode_active;
    let mut host_only = WindowsDesktopHost;
    let mut journal = begin_session(
        &mut host_only,
        &journal_store,
        session_id,
        pid,
        now_secs,
        hide_icons,
    )?;
    let (clean_event, guard_child) = spawn_guard_companion(sid, pid, &journal_store, &crash_store)?;
    let mut ctx = build_host_context(
        pid,
        &heal,
        paths,
        loaded,
        hide_icons,
        os_build,
        log_level_handle,
    );
    start_host_runtime_loop(
        sid,
        &mut ctx,
        &mut host_only,
        &journal_store,
        &mut journal,
        &crash_store,
        &clean_event,
        &guard_child,
    )
}

#[allow(clippy::too_many_arguments)]
fn start_host_runtime_loop(
    sid: &str,
    ctx: &mut HostRuntimeContext,
    host_only: &mut WindowsDesktopHost,
    journal_store: &WindowsJournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &JsonCrashHistoryStore,
    clean_event: &NamedCleanExitEvent,
    guard_child: &DesktopChildProcess,
) -> anyhow::Result<()> {
    let wakeup = HostWakeupSignal::new()?;
    let mut ipc_server = WindowsIpcServer::start(user_pipe_name(sid), Some(wakeup.notifier()))?;
    let monitor = LifecycleMonitor::create(Some(wakeup.notifier()))?;
    let loop_res = drive_host_loop(
        ctx,
        wakeup,
        monitor,
        &mut ipc_server,
        host_only,
        journal_store,
        journal,
        crash_store,
    );
    cleanup_host_session(
        host_only,
        journal_store,
        journal,
        clean_event,
        &mut ipc_server,
        guard_child,
    );
    loop_res
}

fn cleanup_host_session(
    host_only: &mut WindowsDesktopHost,
    journal_store: &WindowsJournalStore,
    journal: &mut deskr_core::StateJournal,
    clean_event: &NamedCleanExitEvent,
    ipc_server: &mut WindowsIpcServer,
    guard_child: &DesktopChildProcess,
) {
    let mut wp_mgr = WindowsWallpaperManager;
    let _ = deskr_features::wallpaper_engine::restore_journaled_wallpaper(
        &mut wp_mgr,
        journal_store,
        journal,
    );
    let _ = end_session(host_only, journal_store, journal);
    let _ = clean_event.signal();
    ipc_server.stop();
    let _ = guard_child.wait_timeout(1500);
}

fn spawn_guard_companion(
    sid: &str,
    pid: u32,
    journal_store: &WindowsJournalStore,
    crash_store: &JsonCrashHistoryStore,
) -> anyhow::Result<(NamedCleanExitEvent, DesktopChildProcess)> {
    let clean_event_name = guard_clean_event_name(sid, pid);
    let clean_event = NamedCleanExitEvent::create(&clean_event_name, sid)?;
    let exe = std::env::current_exe()?;
    let guard_spec = GuardSpawnSpec {
        exe_path: &exe,
        host_pid: pid,
        journal_path: journal_store.path(),
        crash_history_path: crash_store.path(),
        clean_event_name: &clean_event_name,
    };
    let guard_args = build_guard_args(&guard_spec);
    let guard_refs: Vec<&str> = guard_args.iter().map(String::as_str).collect();
    let guard_child = spawn_on_default_desktop(&exe, &guard_refs)?;
    Ok((clean_event, guard_child))
}

#[allow(clippy::too_many_arguments)]
fn build_host_context(
    pid: u32,
    heal: &deskr_host::SelfHealReport,
    paths: &StoragePaths,
    loaded: LoadedHostState,
    hide_icons: bool,
    os_build: String,
    log_level_handle: Option<LogLevelHandle>,
) -> HostRuntimeContext {
    let mut pending_events = Vec::new();
    if heal.safe_mode_active {
        pending_events.push(IpcEvent::SafeModeEntered {
            crash_count: heal.recent_crash_count,
        });
    }
    let motion = fs::read_to_string(&paths.motion_toml)
        .ok()
        .and_then(|raw| MotionConfig::parse_and_validate(&raw).ok())
        .unwrap_or_default();
    let wallpaper = build_wallpaper_runtime(&loaded.config);
    HostRuntimeContext {
        host_pid: pid,
        safe_mode: heal.safe_mode_active,
        safe_mode_reason: heal.safe_mode_reason.clone(),
        recent_crash_count: heal.recent_crash_count,
        dump_file_count: count_local_dump_files(&paths.logs_dir),
        paths: paths.clone(),
        persistence: DebouncedPersistence::new(Duration::from_secs(
            loaded.config.performance.persistence_debounce_secs,
        )),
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
        pending_events,
        autostart_entry_name: WindowsAutostartManager::default_entry_name().to_owned(),
        autostart_command: WindowsAutostartManager::current_host_command().ok(),
        autostart_mgr: Some(Box::new(WindowsAutostartManager::new())),
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper,
    }
}

fn build_wallpaper_runtime(config: &Config) -> HostWallpaperRuntime {
    HostWallpaperRuntime {
        engine: Default::default(),
        manager: (!crate::host_adapter::is_headless_test_desktop()).then(|| {
            Box::new(WindowsWallpaperManager) as Box<dyn deskr_platform::WallpaperManager>
        }),
        default_pictures_dir: deskr_platform_windows::filesystem::WindowsFilesystem
            .known_folder(KnownFolder::Pictures)
            .ok(),
        dirty: config.wallpaper.mode != deskr_core::WallpaperMode::Disabled,
        next_deadline_ms: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn drive_host_loop(
    ctx: &mut HostRuntimeContext,
    wakeup: HostWakeupSignal,
    monitor: LifecycleMonitor,
    ipc_server: &mut WindowsIpcServer,
    host_only: &mut WindowsDesktopHost,
    journal_store: &WindowsJournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &JsonCrashHistoryStore,
) -> anyhow::Result<()> {
    let _ole_guard = OleStaGuard::init().ok();
    let mut lifecycle = HostLifecycleState::default();
    let snap_cfg = SnapConfig::default();
    let (window_events_tx, window_events_rx) = mpsc::channel();
    let mut adapter = crate::host_adapter::create_windows_adapter(ctx, window_events_tx, &wakeup);
    let _ = lifecycle.initialize(&adapter, ctx.doc.state(), &snap_cfg);
    let mut coordinator = crate::host_portal::init_windows_portal_coordinator(
        ctx,
        &mut lifecycle,
        &wakeup,
        &snap_cfg,
    );
    if let Some(ref h) = lifecycle.hierarchy {
        adapter.sync_initial_surfaces(
            h.desktop_root_hwnd,
            ctx.doc.state(),
            &lifecycle.active_placements,
            &lifecycle.monitors,
        );
    }
    let mut driver = WindowsLoopDriver {
        monitor,
        window_events_rx,
        wakeup,
    };
    run_host_event_loop(
        ctx,
        &mut lifecycle,
        &mut driver,
        &mut adapter,
        ipc_server,
        host_only,
        journal_store,
        journal,
        crash_store,
        coordinator.as_mut(),
        &snap_cfg,
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "host_runtime_tests.rs"]
mod tests;
