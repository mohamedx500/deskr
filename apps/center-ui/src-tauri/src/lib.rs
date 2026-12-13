//! Isolated Tauri 2 application root for Deskr Control Center (`deskr-center.exe`).

pub mod args;
pub mod asset_protocol;
pub mod catalog_dto;
pub mod commands;
pub mod ipc_bridge;
pub mod ipc_transport;
pub mod update_commands;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{Emitter, Manager, WindowEvent};

use crate::args::parse_launch_args;
use crate::asset_protocol::handle_asset_request;
use crate::catalog_dto::{AssetCatalogsDto, build_asset_catalogs};
use crate::commands::AppState;
use crate::ipc_bridge::IpcBridge;

const STARTUP_SHOW_FAILSAFE_MS: u64 = 1_800;

/// Launches the ephemeral, single-instance Tauri 2 Control Center.
pub fn run() {
    let started_at = Instant::now();
    let raw_args: Vec<String> = std::env::args().collect();
    if let Ok(true) = deskr_platform_windows::elevation::try_relaunch_unelevated(&raw_args[1..]) {
        return;
    }
    let launch_target = parse_launch_args(&raw_args);
    let bridge = IpcBridge::new();
    // Automatically start `deskr.exe --host` in parallel with WebView2 cold-start so all active
    // themes, settings, and Desktop Boxes come alive immediately with zero manual click required.
    bridge.ensure_auto_start_engine();
    let proto_paths = bridge.paths().clone();
    let window_shown = Arc::new(AtomicBool::new(false));
    let catalogs_cache: Arc<Mutex<Option<AssetCatalogsDto>>> = Arc::new(Mutex::new(None));
    let prewarm_cache = Arc::clone(&catalogs_cache);
    let prewarm_paths = bridge.paths().clone();
    let single_instance_bridge = Arc::clone(&bridge);
    let shutdown_bridge = Arc::clone(&bridge);

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(move |app, argv, _cwd| {
            let target = parse_launch_args(&argv);
            if !single_instance_bridge.is_connected() {
                single_instance_bridge.ensure_auto_start_engine();
            }
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.unminimize();
                let _ = win.show();
                let _ = win.set_focus();
                let _ = win.emit("deskr://navigate", &target);
            }
        }))
        .register_uri_scheme_protocol("deskr-asset", move |_ctx, req| {
            handle_asset_request(&req, &proto_paths)
        })
        .manage(AppState {
            bridge: Arc::clone(&bridge),
            launch_target,
            started_at,
            window_shown: Arc::clone(&window_shown),
            catalogs_cache,
            verified_update: Arc::new(Mutex::new(None)),
            update_cancel: Arc::new(AtomicBool::new(false)),
            update_in_progress: Arc::new(AtomicBool::new(false)),
        })
        .invoke_handler(tauri::generate_handler![
            commands::mark_ready_and_show,
            commands::get_bootstrap_state,
            commands::get_locale_catalog,
            commands::send_ipc,
            commands::save_config,
            commands::start_deskr_engine,
            commands::refresh_catalogs,
            commands::download_catalog_asset,
            commands::copy_to_clipboard,
            update_commands::check_for_updates,
            update_commands::install_verified_update,
            update_commands::cancel_update_download,
            update_commands::open_release_page,
            update_commands::open_microsoft_store_page,
            commands::get_current_desktop_wallpaper,
            commands::pick_native_dialog,
            commands::get_autostart_status,
            commands::set_windows_autostart,
            commands::open_windows_startup_settings,
        ])
        .setup(move |app| {
            let win_cfg = app
                .config()
                .app
                .windows
                .first()
                .cloned()
                .ok_or_else(|| "missing main window config".to_owned())?;
            let _main_win = tauri::WebviewWindowBuilder::from_config(app, &win_cfg)?
                .on_navigation(|url| {
                    let ok = is_allowed_app_origin(url);
                    bench_trace(&format!("NAV ok={ok} url={url}"));
                    ok
                })
                .on_page_load(|_w, payload| {
                    bench_trace(&format!("PAGE_LOAD event={:?} url={}", payload.event(), payload.url()));
                })
                .build()?;

            let app_handle = app.handle().clone();
            bridge.spawn_event_monitor(app_handle.clone());

            // Pre-warm verified external asset catalogs in parallel with WebView2 startup.
            let prewarm_app = app_handle.clone();
            let _ = std::thread::Builder::new()
                .name("deskr-center-catalog-prewarm".to_owned())
                .spawn(move || {
                    let catalogs = build_asset_catalogs(&prewarm_paths);
                    if let Ok(mut g) = prewarm_cache.lock() {
                        *g = Some(catalogs.clone());
                    }
                    bench_trace(&format!(
                        "PREWARM_CATALOGS_DONE elapsed_ms={} walls={} live={} cursors={} themes={} online={}",
                        started_at.elapsed().as_millis(),
                        catalogs.wallpapers.len(),
                        catalogs.live_wallpapers.len(),
                        catalogs.cursor_packs.len(),
                        catalogs.themes.len(),
                        catalogs.online_catalog.len(),
                    ));
                    let _ = prewarm_app.emit("deskr://catalogs-ready", &catalogs);
                });

            // Safe startup failsafe: even if frontend JS throws before first paint, never stay stuck invisible.
            let shown_flag = Arc::clone(&window_shown);
            let failsafe_app = app_handle.clone();
            let _ = std::thread::Builder::new()
                .name("deskr-center-show-failsafe".to_owned())
                .spawn(move || {
                    std::thread::sleep(Duration::from_millis(STARTUP_SHOW_FAILSAFE_MS));
                    if !shown_flag.swap(true, Ordering::AcqRel)
                        && let Some(win) = failsafe_app.get_webview_window("main")
                    {
                        bench_trace(&format!("FAILSAFE=1 PID={}", std::process::id()));
                        let _ = win.show();
                        let _ = win.set_focus();
                    }
                });

            Ok(())
        })
        .on_window_event(move |window, event| {
            if matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed) {
                shutdown_bridge.request_shutdown();
                window.app_handle().exit(0);
            }
        });

    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("deskr-center failed to start: {err}");
    }
}

fn is_allowed_app_origin(url: &tauri::Url) -> bool {
    if url.as_str() == "about:blank" {
        return true;
    }
    let scheme = url.scheme();
    let host = url.host_str().unwrap_or("");
    matches!(
        (scheme, host),
        ("tauri", "localhost") | ("http", "tauri.localhost") | ("https", "tauri.localhost")
    ) || (cfg!(debug_assertions) && scheme == "http" && matches!(host, "localhost" | "127.0.0.1"))
}

pub(crate) fn bench_trace(msg: &str) {
    if let Ok(log_path) = std::env::var("DESKR_CENTER_BENCH_LOG")
        && !log_path.trim().is_empty()
    {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
        {
            let _ = writeln!(f, "{msg}");
        }
    }
}
