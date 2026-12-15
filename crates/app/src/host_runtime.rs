//! Windows resident `--host` runtime wiring single-instance, `--guard`, IPC, and event loop.
#![cfg(windows)]

use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_core::brand::{guard_clean_event_name, mutex_name};
use deskr_core::{SnapConfig, StoragePaths};
use deskr_features::logging::LogLevelHandle;
use deskr_host::guard_process::{GuardSpawnSpec, build_guard_args};
use deskr_host::{
    HostError, HostLifecycleState, HostLoopDriver, HostRuntimeContext, begin_session, end_session,
    run_host_event_loop, startup_self_heal_with_crashes,
};
use deskr_ipc::{ClientMode, IpcRequest, user_pipe_name};
use deskr_platform::{
    DesktopLifecycleEvent, JournalStore, JsonCrashHistoryStore, MonitorTopologyProvider,
    SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::crash_dump::install_minidump_handler;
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

use crate::crash_hook::{clear_last_host_error, init_logging, resolve_storage_paths};
use crate::host_runtime_init::{
    LoadedHostState, active_windows_autostart_manager, active_windows_cursor_manager,
    active_windows_personalization_manager, build_host_context, load_config_and_doc,
};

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

    fn set_user_idle_input_wakeup(&mut self, armed: bool) {
        self.monitor.set_user_idle_input_wakeup(armed);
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
    let pid = std::process::id();
    let session_id = derive_session_id(now_dur, pid);
    let mut host_only = WindowsDesktopHost;
    let wakeup = HostWakeupSignal::new()?;
    let monitor = LifecycleMonitor::create(Some(wakeup.notifier()))?;
    let (heal, mut journal) = {
        let _startup_lock = journal_store.acquire_lock()?;
        let heal = startup_self_heal_with_crashes(
            &journal_store,
            &crash_store,
            now_secs,
            loaded.config.general.safe_mode_window_secs,
            loaded.config.general.safe_mode_crash_threshold,
        )?;
        let mut journal = begin_session(
            &mut host_only,
            &journal_store,
            session_id,
            pid,
            now_secs,
            false,
        )?;
        capture_initial_desktop_context(&mut journal);
        journal_store.save(&journal)?;
        (heal, journal)
    };
    let (clean_event, guard_child) =
        spawn_guard_companion(sid, pid, session_id, &journal_store, &crash_store);
    let mut ctx = build_host_context(pid, &heal, paths, loaded, false, os_build, log_level_handle);
    start_host_runtime_loop(
        sid,
        &mut ctx,
        wakeup,
        monitor,
        &mut host_only,
        &journal_store,
        &mut journal,
        &crash_store,
        clean_event.as_ref(),
        guard_child.as_ref(),
    )
}

#[allow(clippy::too_many_arguments)]
fn start_host_runtime_loop(
    sid: &str,
    ctx: &mut HostRuntimeContext,
    wakeup: HostWakeupSignal,
    monitor: LifecycleMonitor,
    host_only: &mut WindowsDesktopHost,
    journal_store: &WindowsJournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &JsonCrashHistoryStore,
    clean_event: Option<&NamedCleanExitEvent>,
    guard_child: Option<&DesktopChildProcess>,
) -> anyhow::Result<()> {
    let mut ipc_server: Option<WindowsIpcServer> = None;
    let loop_res = drive_host_loop(
        sid,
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
        ipc_server.as_mut(),
        guard_child,
    );
    loop_res
}

fn cleanup_host_session(
    host_only: &mut WindowsDesktopHost,
    journal_store: &WindowsJournalStore,
    journal: &mut deskr_core::StateJournal,
    clean_event: Option<&NamedCleanExitEvent>,
    ipc_server: Option<&mut WindowsIpcServer>,
    guard_child: Option<&DesktopChildProcess>,
) {
    let mut wp_mgr = WindowsWallpaperManager;
    let _ = deskr_features::wallpaper_engine::restore_journaled_wallpaper(
        &mut wp_mgr,
        journal_store,
        journal,
    );
    let mut cur_mgr = active_windows_cursor_manager();
    let _ = deskr_features::cursor_engine::restore_journaled_cursors(
        &mut cur_mgr,
        journal_store,
        journal,
    );
    cur_mgr.cleanup_test_subkey();
    let mut pers_mgr = active_windows_personalization_manager();
    let _ = deskr_features::theme_engine::restore_journaled_personalization(
        &mut pers_mgr,
        journal_store,
        journal,
    );
    pers_mgr.cleanup_test_subkey();
    active_windows_autostart_manager().cleanup_test_subkey();
    if !crate::host_adapter::is_headless_test_desktop() {
        deskr_platform_windows::shell_context_menu::cleanup_registered_desktop_menu();
    }
    let _ = end_session(host_only, journal_store, journal);
    if let Some(ev) = clean_event {
        let _ = ev.signal();
    }
    if let Some(server) = ipc_server {
        server.stop();
    }
    if let Some(child) = guard_child {
        let _ = child.wait_timeout(1500);
    }
}

fn capture_initial_desktop_context(journal: &mut deskr_core::StateJournal) {
    if crate::host_adapter::is_headless_test_desktop() {
        return;
    }
    journal.observed_explorer_pid = deskr_platform_windows::icon_visibility::current_explorer_pid();
    let monitors = WindowsDesktopHost.enumerate_monitors().unwrap_or_default();
    if let Ok(items) =
        deskr_platform_windows::shell_desktop_view::read_native_desktop_items(&monitors)
    {
        journal.desktop_item_contexts = items;
    }
}

fn spawn_guard_companion(
    sid: &str,
    pid: u32,
    session_id: u64,
    journal_store: &WindowsJournalStore,
    crash_store: &JsonCrashHistoryStore,
) -> (Option<NamedCleanExitEvent>, Option<DesktopChildProcess>) {
    match try_spawn_guard_companion(sid, pid, session_id, journal_store, crash_store) {
        Ok((ev, child)) => (Some(ev), Some(child)),
        Err(err) => {
            tracing::warn!(
                error = %err,
                "failed to launch --guard watchdog; continuing resident host normally"
            );
            (None, None)
        }
    }
}

fn try_spawn_guard_companion(
    sid: &str,
    pid: u32,
    session_id: u64,
    journal_store: &WindowsJournalStore,
    crash_store: &JsonCrashHistoryStore,
) -> anyhow::Result<(NamedCleanExitEvent, DesktopChildProcess)> {
    let clean_event_name = guard_clean_event_name(sid, pid);
    let clean_event = NamedCleanExitEvent::create(&clean_event_name, sid)?;
    let exe = std::env::current_exe()?;
    let guard_spec = GuardSpawnSpec {
        exe_path: &exe,
        host_pid: pid,
        session_id: Some(session_id),
        journal_path: journal_store.path(),
        crash_history_path: crash_store.path(),
        clean_event_name: &clean_event_name,
    };
    let guard_args = build_guard_args(&guard_spec);
    let guard_refs: Vec<&str> = guard_args.iter().map(String::as_str).collect();
    let guard_child = spawn_on_default_desktop(&exe, &guard_refs)?;
    Ok((clean_event, guard_child))
}

fn init_lifecycle_and_surfaces(
    ctx: &mut HostRuntimeContext,
    journal: &deskr_core::StateJournal,
    wakeup: &HostWakeupSignal,
    snap_cfg: &SnapConfig,
) -> (
    HostLifecycleState,
    crate::host_surface::WindowsSurfaceAdapter,
    Option<deskr_features::portal_inbox::PortalInboxCoordinator>,
    mpsc::Receiver<DesktopLifecycleEvent>,
) {
    let mut lifecycle = HostLifecycleState::default();
    let (window_events_tx, window_events_rx) = mpsc::channel();
    let mut adapter = crate::host_adapter::create_windows_adapter(
        ctx,
        &journal.desktop_item_contexts,
        window_events_tx,
        wakeup,
    );
    let _ = lifecycle.initialize(&adapter, ctx.doc.state(), snap_cfg);
    lifecycle.is_remote = deskr_platform_windows::desktop_session::is_remote_session();
    let coordinator =
        crate::host_portal::init_windows_portal_coordinator(ctx, &mut lifecycle, wakeup, snap_cfg);
    if let Some(ref h) = lifecycle.hierarchy {
        adapter.sync_initial_surfaces(
            h.desktop_root_hwnd,
            ctx.doc.state(),
            &lifecycle.active_placements,
            &lifecycle.monitors,
        );
    }
    (lifecycle, adapter, coordinator, window_events_rx)
}

#[allow(clippy::too_many_arguments)]
fn drive_host_loop(
    sid: &str,
    ctx: &mut HostRuntimeContext,
    wakeup: HostWakeupSignal,
    monitor: LifecycleMonitor,
    ipc_server_slot: &mut Option<WindowsIpcServer>,
    host_only: &mut WindowsDesktopHost,
    journal_store: &WindowsJournalStore,
    journal: &mut deskr_core::StateJournal,
    crash_store: &JsonCrashHistoryStore,
) -> anyhow::Result<()> {
    let _ole_guard = OleStaGuard::init().ok();
    let snap_cfg = SnapConfig::default();
    let (mut lifecycle, mut adapter, mut coordinator, window_events_rx) =
        init_lifecycle_and_surfaces(ctx, journal, &wakeup, &snap_cfg);
    // Open the IPC pipe only once initial desktop surfaces are ready so Control Center gets instant responses.
    *ipc_server_slot = Some(WindowsIpcServer::start(
        user_pipe_name(sid),
        Some(wakeup.notifier()),
    )?);
    clear_last_host_error(&ctx.paths.logs_dir);
    let mut driver = WindowsLoopDriver {
        monitor,
        window_events_rx,
        wakeup,
    };
    let loop_res = match ipc_server_slot.as_mut() {
        Some(ipc_server) => run_host_event_loop(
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
        ),
        None => Ok(()),
    };
    deskr_host::restore_native_icons_for_shutdown(ctx, &mut adapter, journal_store, journal);
    adapter.shutdown_surfaces();
    loop_res?;
    Ok(())
}

#[cfg(test)]
#[path = "host_runtime_tests.rs"]
mod tests;
