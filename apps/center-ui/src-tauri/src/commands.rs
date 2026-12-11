//! Typed Tauri invoke commands for Deskr Control Center (IPC, offline fallback, assets, and dialogs).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use deskr_core::{BoxId, CatalogDownloadPhase, CatalogDownloadProgress, Config};
use deskr_features::asset_library_live::discover_online_catalog;
use deskr_features::online_catalog_manager::{
    CatalogDownloadTracker, download_and_install_catalog_entry,
};
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::{
    Clipboard, SystemMetadata, VerifiedUpdateOutcome, VisualPreferencesProvider,
    check_signed_release,
};
use deskr_platform_windows::catalog_winhttp::WindowsCatalogDownloader;
use deskr_platform_windows::clipboard::WindowsClipboard;
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::shell_dialogs::{
    pick_folder_dialog, pick_open_file_dialog, pick_open_files_dialog,
};
use deskr_platform_windows::update_winhttp::WindowsUpdateClient;
use deskr_platform_windows::visual_prefs::WindowsVisualPreferencesProvider;
use serde::Serialize;
use tauri::{AppHandle, Emitter, State, WebviewWindow};

use crate::args::LaunchTarget;
use crate::asset_protocol::resolve_current_desktop_wallpaper;
use crate::catalog_dto::{
    AssetCatalogsDto, BootstrapStateDto, LocaleBundleDto, OsVisualPrefsDto, build_asset_catalogs,
    build_locale_bundle, build_shell_preset_catalogs,
};
use crate::ipc_bridge::{IpcBridge, read_config_or_default};

/// Metadata for the user's active Windows desktop wallpaper served via `deskr-asset://system/current-wallpaper`.
#[derive(Debug, Clone, Serialize)]
pub struct DesktopWallpaperDto {
    pub url: Option<String>,
    pub bg_color_hex: String,
    pub fit: String,
}

/// Shared Tauri application state owned by `deskr-center.exe`.
pub struct AppState {
    pub bridge: Arc<IpcBridge>,
    pub launch_target: LaunchTarget,
    pub started_at: Instant,
    pub window_shown: Arc<AtomicBool>,
    pub catalogs_cache: Arc<Mutex<Option<AssetCatalogsDto>>>,
}

/// Serializable update check result returned to Settings / About views.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UpdateCheckDto {
    OptInDisabled,
    UpToDate {
        current_version: String,
    },
    UpdateAvailable {
        version: String,
        tag: String,
        download_url: String,
        sha256: String,
    },
}

/// Reveals the hidden window cleanly after first paint (cancelling the Rust failsafe watchdog).
#[tauri::command]
pub fn mark_ready_and_show(window: WebviewWindow, state: State<'_, AppState>) {
    let elapsed_ms = state.started_at.elapsed().as_millis();
    let was_shown = state.window_shown.swap(true, Ordering::AcqRel);
    crate::bench_trace(&format!(
        "MARK_READY elapsed_ms={elapsed_ms} was_shown={was_shown} PID={}",
        std::process::id()
    ));
    let _ = window.show();
    let _ = window.set_focus();
}

/// Returns complete initial state asynchronously off the UI thread for instant first paint.
#[tauri::command]
pub async fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapStateDto, String> {
    let bridge = Arc::clone(&state.bridge);
    let launch_target = state.launch_target.clone();
    let started_at = state.started_at;
    let catalogs_cache = Arc::clone(&state.catalogs_cache);

    tauri::async_runtime::spawn_blocking(move || {
        crate::bench_trace(&format!(
            "BOOTSTRAP_START elapsed_ms={}",
            started_at.elapsed().as_millis()
        ));
        let os_prefs: OsVisualPrefsDto = WindowsVisualPreferencesProvider
            .read_visual_preferences()
            .into();
        let os_build = WindowsSystemMetadata.os_build_string();
        let os_build_number = deskr_core::parse_windows_build_number(&os_build);
        let paths = bridge.paths();
        let (taskbar_presets, start_menu_presets) =
            build_shell_preset_catalogs(paths, os_build_number);

        let host_status = match bridge.send(IpcRequest::GetHostStatus) {
            Ok(IpcResponse::HostStatus(s)) => Some(s),
            _ => None,
        };
        let connected = host_status.is_some();

        let config = if connected {
            match bridge.send(IpcRequest::GetConfig) {
                Ok(IpcResponse::Config(c)) => *c,
                _ => read_config_or_default(&paths.config_toml),
            }
        } else {
            read_config_or_default(&paths.config_toml)
        };

        let boxes = if connected {
            match bridge.send(IpcRequest::ListBoxes) {
                Ok(IpcResponse::Boxes(b)) => b,
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let focus_box_id = launch_target
            .box_id
            .map(BoxId)
            .filter(|id| boxes.iter().any(|b| b.id == *id))
            .or_else(|| boxes.first().map(|b| b.id));

        let selected_box = if connected {
            focus_box_id.and_then(|id| match bridge.send(IpcRequest::GetBoxDetails(id)) {
                Ok(IpcResponse::BoxDetails(d)) => Some(d),
                _ => None,
            })
        } else {
            None
        };

        let snapshots = if connected {
            match bridge.send(IpcRequest::ListSnapshots) {
                Ok(IpcResponse::Snapshots(s)) => s,
                _ => Vec::new(),
            }
        } else {
            Vec::new()
        };

        let diagnostics = if connected {
            match bridge.send(IpcRequest::GetDiagnostics) {
                Ok(IpcResponse::Diagnostics(d)) => Some(d),
                _ => None,
            }
        } else {
            None
        };

        let wallpaper_status = if connected {
            match bridge.send(IpcRequest::GetWallpaperStatus) {
                Ok(IpcResponse::WallpaperStatus(w)) => Some(w),
                _ => None,
            }
        } else {
            None
        };

        let cursor_status = if connected {
            match bridge.send(IpcRequest::GetCursorStatus) {
                Ok(IpcResponse::CursorStatus(c)) => Some(c),
                _ => None,
            }
        } else {
            None
        };

        let theme_status = if connected {
            match bridge.send(IpcRequest::GetThemeStatus) {
                Ok(IpcResponse::ThemeStatus(t)) => Some(t),
                _ => None,
            }
        } else {
            None
        };

        let widget_status = if connected {
            match bridge.send(IpcRequest::GetWidgetStatus) {
                Ok(IpcResponse::WidgetStatus(w)) => Some(w),
                _ => None,
            }
        } else {
            None
        };

        let locale_bundle = build_locale_bundle(&config.general.locale);
        let cached = catalogs_cache.lock().ok().and_then(|g| g.clone());
        let (catalogs, catalogs_ready) = match cached {
            Some(c) => (c, true),
            None => (
                AssetCatalogsDto {
                    wallpapers: Vec::new(),
                    live_wallpapers: Vec::new(),
                    cursor_packs: Vec::new(),
                    themes: Vec::new(),
                    online_catalog: Vec::new(),
                },
                false,
            ),
        };
        crate::bench_trace(&format!(
            "BOOTSTRAP_DONE elapsed_ms={} catalogs_ready={} walls={} cursors={} themes={}",
            started_at.elapsed().as_millis(),
            catalogs_ready,
            catalogs.wallpapers.len(),
            catalogs.cursor_packs.len(),
            catalogs.themes.len(),
        ));

        let last_host_error = if connected {
            None
        } else {
            bridge.read_last_host_error()
        };

        BootstrapStateDto {
            connected,
            os_build,
            os_build_number,
            is_portable: paths.is_portable,
            config_path: paths.config_toml.to_string_lossy().into_owned(),
            data_dir: paths.root_dir.to_string_lossy().into_owned(),
            logs_dir: paths.logs_dir.to_string_lossy().into_owned(),
            last_host_error,
            host_status,
            config,
            boxes,
            selected_box,
            snapshots,
            diagnostics,
            wallpaper_status,
            cursor_status,
            theme_status,
            widget_status,
            os_prefs,
            catalogs,
            catalogs_ready,
            taskbar_presets,
            start_menu_presets,
            locale_bundle,
            launch_target,
        }
    })
    .await
    .map_err(|e| format!("bootstrap task failed: {e}"))
}

/// Returns the authoritative localized string bundle (`en` or `ar`) shared with `--host`.
#[tauri::command]
pub fn get_locale_catalog(locale: String) -> LocaleBundleDto {
    build_locale_bundle(&locale)
}

/// Sends any typed [`IpcRequest`] to `--host` (or offline fallback when supported) off the UI thread.
#[tauri::command]
pub async fn send_ipc(request: IpcRequest, state: State<'_, AppState>) -> Result<IpcResponse, String> {
    let bridge = Arc::clone(&state.bridge);
    tauri::async_runtime::spawn_blocking(move || bridge.send(request))
        .await
        .map_err(|e| format!("IPC task failed: {e}"))?
}

/// Validates and persists `Config` via live `--host` IPC or atomic offline `config.toml` fallback.
#[tauri::command]
pub async fn save_config(config: Config, state: State<'_, AppState>) -> Result<bool, String> {
    let bridge = Arc::clone(&state.bridge);
    tauri::async_runtime::spawn_blocking(move || {
        config
            .validate()
            .map_err(|e| format!("configuration validation failed: {e}"))?;
        match bridge.send(IpcRequest::UpdateConfig(Box::new(config)))? {
            IpcResponse::Ack => Ok(bridge.is_connected()),
            IpcResponse::Error { message, .. } => Err(message),
            other => Err(format!(
                "unexpected host response while saving configuration: {other:?}"
            )),
        }
    })
    .await
    .map_err(|e| format!("save_config task failed: {e}"))?
}

/// Starts `deskr.exe --host` if offline and establishes the named-pipe connection.
#[tauri::command]
pub async fn start_deskr_engine(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let bridge = Arc::clone(&state.bridge);
    tauri::async_runtime::spawn_blocking(move || bridge.start_host_engine(&app))
        .await
        .map_err(|e| format!("start engine task failed: {e}"))?
}

/// Refreshes verified read-only + writable user asset catalogs asynchronously off the UI thread.
#[tauri::command]
pub async fn refresh_catalogs(state: State<'_, AppState>) -> Result<AssetCatalogsDto, String> {
    let bridge = Arc::clone(&state.bridge);
    let cache = Arc::clone(&state.catalogs_cache);
    let started_at = state.started_at;
    tauri::async_runtime::spawn_blocking(move || {
        let catalogs = build_asset_catalogs(bridge.paths());
        if let Ok(mut g) = cache.lock() {
            *g = Some(catalogs.clone());
        }
        crate::bench_trace(&format!(
            "CATALOGS_READY elapsed_ms={} walls={} cursors={} themes={}",
            started_at.elapsed().as_millis(),
            catalogs.wallpapers.len(),
            catalogs.cursor_packs.len(),
            catalogs.themes.len(),
        ));
        catalogs
    })
    .await
    .map_err(|e| format!("refresh_catalogs task failed: {e}"))
}

/// Downloads, SHA-256-verifies, and installs an online catalog asset into writable user storage.
#[tauri::command]
pub async fn download_catalog_asset(
    entry_id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CatalogDownloadProgress, String> {
    let paths = state.bridge.paths().clone();
    let cache = Arc::clone(&state.catalogs_cache);
    tauri::async_runtime::spawn_blocking(move || {
        let item = discover_online_catalog()
            .into_iter()
            .find(|e| e.entry.id == entry_id)
            .ok_or_else(|| format!("unknown online catalog entry: {entry_id}"))?;
        let tracker = CatalogDownloadTracker::default();
        let poll_tracker = tracker.clone();
        let poll_done = Arc::new(AtomicBool::new(false));
        let poll_flag = Arc::clone(&poll_done);
        let poll_app = app.clone();
        let poll_id = item.entry.id.clone();
        let poller = std::thread::spawn(move || {
            while !poll_flag.load(Ordering::Acquire) {
                if let Some(p) = poll_tracker.get(&poll_id) {
                    let _ = poll_app.emit("deskr://catalog-download", &p);
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
        });
        let res = download_and_install_catalog_entry(
            &item.entry,
            &paths,
            &WindowsCatalogDownloader,
            &tracker,
        );
        poll_done.store(true, Ordering::Release);
        let _ = poller.join();
        match res {
            Ok(installed_path) => {
                let done = CatalogDownloadProgress {
                    asset_id: item.entry.id,
                    phase: CatalogDownloadPhase::Completed,
                    bytes_downloaded: item.entry.file_size_bytes,
                    total_bytes: item.entry.file_size_bytes,
                    installed_path: Some(installed_path.to_string_lossy().into_owned()),
                    error: None,
                };
                let catalogs = build_asset_catalogs(&paths);
                if let Ok(mut g) = cache.lock() {
                    *g = Some(catalogs.clone());
                }
                let _ = app.emit("deskr://catalog-download", &done);
                let _ = app.emit("deskr://catalogs-ready", &catalogs);
                Ok(done)
            }
            Err(err) => {
                let failed = CatalogDownloadProgress {
                    asset_id: item.entry.id,
                    phase: CatalogDownloadPhase::Failed,
                    bytes_downloaded: 0,
                    total_bytes: item.entry.file_size_bytes,
                    installed_path: None,
                    error: Some(err.to_string()),
                };
                let _ = app.emit("deskr://catalog-download", &failed);
                Err(err.to_string())
            }
        }
    })
    .await
    .map_err(|e| format!("download task failed: {e}"))?
}

/// Copies sanitized text (such as a PII-scrubbed diagnostic report) to the Windows clipboard.
#[tauri::command]
pub fn copy_to_clipboard(text: String) -> Result<(), String> {
    WindowsClipboard
        .set_text(&text)
        .map_err(|e| format!("clipboard copy failed: {e}"))
}

/// Runs an explicit opt-in CNG ECDSA P-256 signed release check.
#[tauri::command]
pub fn check_for_updates(opt_in: bool) -> Result<UpdateCheckDto, String> {
    let outcome = check_signed_release(&WindowsUpdateClient, opt_in, env!("CARGO_PKG_VERSION"), None, None)
        .map_err(|e| format!("update check failed: {e}"))?;
    Ok(match outcome {
        VerifiedUpdateOutcome::OptInDisabled => UpdateCheckDto::OptInDisabled,
        VerifiedUpdateOutcome::UpToDate { current_version } => {
            UpdateCheckDto::UpToDate { current_version }
        }
        VerifiedUpdateOutcome::UpdateAvailable {
            version,
            tag,
            download_url,
            sha256,
        } => UpdateCheckDto::UpdateAvailable {
            version,
            tag,
            download_url,
            sha256,
        },
    })
}

/// Reads the user's real active Windows desktop wallpaper metadata (served over the sandboxed `deskr-asset` route).
#[tauri::command]
pub async fn get_current_desktop_wallpaper(
    state: State<'_, AppState>,
) -> Result<DesktopWallpaperDto, String> {
    let paths = state.bridge.paths().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let resolved = resolve_current_desktop_wallpaper(&paths);
        let url = resolved.path.map(|_| {
            format!(
                "http://deskr-asset.localhost/system/current-wallpaper?v={}-{}",
                resolved.mtime_secs, resolved.file_size
            )
        });
        DesktopWallpaperDto {
            url,
            bg_color_hex: format!("#{:06x}", resolved.bg_color_rgb & 0x00ff_ffff),
            fit: resolved.fit.to_owned(),
        }
    })
    .await
    .map_err(|e| format!("wallpaper query task failed: {e}"))
}

/// Opens a native Win32 file/folder picker owned by the Control Center window (zero frontend `fs` permissions).
#[tauri::command]
pub fn pick_native_dialog(window: WebviewWindow, kind: String) -> Vec<String> {
    let hwnd = window
        .hwnd()
        .map_or(0isize, |h| h.0 as isize);
    match kind.as_str() {
        "wallpapers" => pick_open_files_dialog(
            hwnd,
            "Choose wallpaper images",
            "Images (*.webp;*.png;*.jpg;*.jpeg;*.bmp)",
            "*.webp;*.png;*.jpg;*.jpeg;*.bmp",
        ),
        "cursor_pack" => pick_folder_dialog(hwnd, "Import cursor pack folder")
            .into_iter()
            .collect(),
        "cursor_file" => pick_open_file_dialog(
            hwnd,
            "Choose cursor file",
            "Cursor files (*.cur;*.ani;*.svg)",
            "*.cur;*.ani;*.svg",
        )
        .into_iter()
        .collect(),
        "theme_bundle" => pick_open_file_dialog(
            hwnd,
            "Import .deskrtheme bundle",
            "Deskr Theme (*.deskrtheme)",
            "*.deskrtheme",
        )
        .into_iter()
        .collect(),
        "ics_file" => pick_open_file_dialog(
            hwnd,
            "Import .ics calendar",
            "iCalendar (*.ics)",
            "*.ics",
        )
        .into_iter()
        .collect(),
        _ => Vec::new(),
    }
}
