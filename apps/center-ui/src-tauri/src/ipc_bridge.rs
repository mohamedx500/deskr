//! Shared Named Pipe IPC bridge, offline `config.toml` fallback, and background event watcher.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use deskr_core::{Config, StoragePaths};
use deskr_ipc::{IpcEvent, IpcRequest, IpcResponse};
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::ipc_transport::{DEFAULT_IPC_TIMEOUT_MS, OverlappedIpcClient};

/// Event payload emitted to the frontend whenever `--host` connects or disconnects.
#[derive(Debug, Clone, Serialize)]
pub struct ConnectionChangedPayload {
    pub connected: bool,
}

/// Thread-safe bridge coordinating live `--host` IPC and offline `config.toml` fallback.
pub struct IpcBridge {
    client: Mutex<Option<OverlappedIpcClient>>,
    app_handle: Mutex<Option<AppHandle>>,
    paths: StoragePaths,
    connected: AtomicBool,
    shutdown: AtomicBool,
    wake: (Mutex<bool>, Condvar),
}

impl IpcBridge {
    /// Resolves storage paths and attempts an initial fast connection (`250 ms`) to `--host`.
    #[must_use]
    pub fn new() -> Arc<Self> {
        let paths = resolve_center_storage_paths();
        let initial = OverlappedIpcClient::connect_default(250).ok();
        let connected = initial.is_some();
        Arc::new(Self {
            client: Mutex::new(initial),
            app_handle: Mutex::new(None),
            paths,
            connected: AtomicBool::new(connected),
            shutdown: AtomicBool::new(false),
            wake: (Mutex::new(false), Condvar::new()),
        })
    }

    fn set_connected(&self, connected: bool) {
        let prev = self.connected.swap(connected, Ordering::AcqRel);
        if prev != connected
            && let Ok(guard) = self.app_handle.lock()
            && let Some(ref app) = *guard
        {
            let _ = app.emit(
                "deskr://connection-changed",
                ConnectionChangedPayload { connected },
            );
        }
    }

    /// Returns resolved storage paths (`portable.flag` / `%LOCALAPPDATA%\deskr`).
    #[must_use]
    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    /// Returns `true` when currently connected to a live `--host` process.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    /// Reads the latest persisted host startup/runtime error from `logs/last_host_error.txt`, if any.
    #[must_use]
    pub fn read_last_host_error(&self) -> Option<String> {
        let p = self.paths.logs_dir.join("last_host_error.txt");
        fs::read_to_string(p)
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }

    /// Signals the background monitor thread to exit cleanly without blocking the UI thread.
    pub fn request_shutdown(&self) {
        self.shutdown.store(true, Ordering::Release);
        if let Ok(mut guard) = self.wake.0.lock() {
            *guard = true;
            self.wake.1.notify_all();
        }
        if let Ok(mut guard) = self.client.try_lock() {
            *guard = None;
        }
    }

    /// Sends one [`IpcRequest`] with bounded `3000 ms` timeout and automatic offline `config.toml` fallback.
    pub fn send(&self, req: IpcRequest) -> Result<IpcResponse, String> {
        let mut guard = self
            .client
            .lock()
            .map_err(|_| "IPC bridge lock poisoned".to_owned())?;

        if guard.is_none() {
            *guard = OverlappedIpcClient::connect_default(250).ok();
        }

        if let Some(ref mut client) = *guard {
            match client.request(req.clone(), DEFAULT_IPC_TIMEOUT_MS) {
                Ok(resp) => {
                    drop(guard);
                    self.set_connected(true);
                    return Ok(resp);
                }
                Err(_) => {
                    *guard = OverlappedIpcClient::connect_default(500).ok();
                    if let Some(ref mut retry) = *guard
                        && let Ok(resp) = retry.request(req.clone(), DEFAULT_IPC_TIMEOUT_MS)
                    {
                        drop(guard);
                        self.set_connected(true);
                        return Ok(resp);
                    }
                    *guard = None;
                }
            }
        }
        drop(guard);

        self.set_connected(false);
        handle_offline_request(req, &self.paths.config_toml)
    }

    /// Launches sibling `deskr.exe --host` on `WinSta0\Default` and connects once the pipe comes online.
    pub fn start_host_engine(&self, app: &AppHandle) -> Result<bool, String> {
        if let Ok(mut slot) = self.app_handle.lock()
            && slot.is_none()
        {
            *slot = Some(app.clone());
        }
        if self.send(IpcRequest::Ping).is_ok() {
            return Ok(true);
        }
        let host_exe = locate_deskr_host_exe()
            .ok_or_else(|| "could not locate deskr.exe beside deskr-center.exe".to_owned())?;
        let child = spawn_on_default_desktop(&host_exe, &["--host"])
            .map_err(|e| format!("failed to start deskr.exe --host: {e}"))?;

        let deadline = Instant::now() + Duration::from_millis(6000);
        while Instant::now() < deadline {
            if let Ok(client) = OverlappedIpcClient::connect_default(250) {
                if let Ok(mut guard) = self.client.lock() {
                    *guard = Some(client);
                }
                self.set_connected(true);
                return Ok(true);
            }
            if let Ok(Some(exit_code)) = child.wait_timeout(0) {
                if let Ok(client) = OverlappedIpcClient::connect_default(250) {
                    if let Ok(mut guard) = self.client.lock() {
                        *guard = Some(client);
                    }
                    self.set_connected(true);
                    return Ok(true);
                }
                if let Some(err_text) = self.read_last_host_error() {
                    return Err(err_text);
                }
                return Err(format!(
                    "Deskr Engine exited unexpectedly during startup (code {exit_code}). Check Diagnostics for logs."
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if let Some(err_text) = self.read_last_host_error() {
            return Err(err_text);
        }
        Ok(false)
    }

    /// Spawns a lightweight background watcher forwarding `--host` push events and connection transitions.
    pub fn spawn_event_monitor(self: &Arc<Self>, app: AppHandle) {
        if let Ok(mut slot) = self.app_handle.lock() {
            *slot = Some(app.clone());
        }
        let bridge = Arc::clone(self);
        let _ = std::thread::Builder::new()
            .name("deskr-center-ipc-watch".to_owned())
            .spawn(move || bridge.monitor_loop(&app));
    }

    fn monitor_loop(&self, app: &AppHandle) {
        let mut backoff_ms = 1_000u64;
        while !self.shutdown.load(Ordering::Acquire) {
            let sleep_ms = if self.is_connected() {
                backoff_ms = 1_000;
                self.poll_connected_events(app);
                500
            } else {
                self.try_background_reconnect(app);
                let cur = backoff_ms;
                backoff_ms = (backoff_ms * 2).min(5_000);
                cur
            };

            if let Ok(guard) = self.wake.0.lock() {
                if *guard || self.shutdown.load(Ordering::Acquire) {
                    break;
                }
                let _ = self
                    .wake
                    .1
                    .wait_timeout(guard, Duration::from_millis(sleep_ms));
            }
        }
    }

    fn poll_connected_events(&self, app: &AppHandle) {
        let events: Result<Vec<IpcEvent>, bool> = {
            let Ok(mut guard) = self.client.lock() else {
                return;
            };
            match guard.as_mut() {
                Some(client) => match client.drain_available_events() {
                    Ok(evs) => Ok(evs),
                    Err(_) => {
                        *guard = None;
                        Err(true)
                    }
                },
                None => Err(false),
            }
        };
        match events {
            Ok(evs) => {
                for ev in evs {
                    let _ = app.emit("deskr://host-event", &ev);
                }
            }
            Err(was_connected) => {
                if was_connected {
                    self.set_connected(false);
                }
            }
        }
    }

    fn try_background_reconnect(&self, _app: &AppHandle) {
        if let Ok(client) = OverlappedIpcClient::connect_default(150) {
            if let Ok(mut guard) = self.client.lock()
                && guard.is_none()
            {
                *guard = Some(client);
            }
            self.set_connected(true);
        }
    }
}

/// Resolves storage paths matching `deskr.exe` (`DESKR_DATA_DIR`, `portable.flag`, or `%LOCALAPPDATA%\deskr`).
#[must_use]
pub fn resolve_center_storage_paths() -> StoragePaths {
    if let Some(override_dir) = std::env::var_os("DESKR_DATA_DIR") {
        let p = PathBuf::from(override_dir);
        if !p.as_os_str().is_empty() {
            return StoragePaths::from_root(p, false);
        }
    }
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let local_app = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    StoragePaths::resolve(exe_dir.as_deref(), local_app.as_deref())
}

fn locate_deskr_host_exe() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("deskr.exe");
        if sibling.is_file() {
            return Some(sibling);
        }
        // Support running directly from repo build trees (e.g. apps/center-ui/src-tauri/target/release).
        for ancestor in dir.ancestors().skip(1).take(6) {
            for rel in ["target/release/deskr.exe", "target/debug/deskr.exe"] {
                let cand = ancestor.join(rel);
                if cand.is_file() {
                    return Some(cand);
                }
            }
        }
    }
    None
}

fn handle_offline_request(req: IpcRequest, config_path: &Path) -> Result<IpcResponse, String> {
    match req {
        IpcRequest::GetConfig => Ok(IpcResponse::Config(Box::new(read_config_or_default(
            config_path,
        )))),
        IpcRequest::UpdateConfig(cfg) => {
            write_config_atomic(&cfg, config_path)?;
            Ok(IpcResponse::Ack)
        }
        IpcRequest::ApplyFirstRunPreset {
            theme_mode, locale, ..
        } => {
            let mut cfg = read_config_or_default(config_path);
            cfg.general.locale = locale;
            cfg.general.first_run_completed = true;
            cfg.appearance.theme_mode = theme_mode;
            write_config_atomic(&cfg, config_path)?;
            Ok(IpcResponse::Ack)
        }
        _ => Err("Engine offline — start Deskr Engine to apply live desktop actions".to_owned()),
    }
}

/// Reads and validates `config.toml` from disk, falling back to `Config::default()`.
#[must_use]
pub fn read_config_or_default(path: &Path) -> Config {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| Config::parse_and_validate(&raw).ok())
        .unwrap_or_default()
}

fn write_config_atomic(cfg: &Config, path: &Path) -> Result<(), String> {
    let text = cfg
        .to_toml_string()
        .map_err(|e| format!("invalid config: {e}"))?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir config dir: {e}"))?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text.as_bytes()).map_err(|e| format!("write config.toml.tmp: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| format!("rename config.toml: {e}"))?;
    Ok(())
}
