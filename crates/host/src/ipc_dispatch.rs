//! IPC request dispatch and status/diagnostics projection inside `--host`.

use std::time::Duration;

use deskr_core::{
    BoxAppearance, Config, DesktopDocument, DiagnosticInput, MotionConfig, StateJournal,
    StoragePaths, build_diagnostic_report,
};
use deskr_features::logging::{LogLevelHandle, read_recent_warn_error_lines};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::store::RedbStore;
use deskr_ipc::{
    DiagnosticsInfo, HostStatusInfo, IpcEnvelope, IpcErrorCode, IpcEvent, IpcPayload, IpcRequest,
    IpcResponse, PROTOCOL_VERSION, decode_wire_frame, encode_wire_frame,
};
use deskr_platform::{AutostartManager, CrashHistoryStore, DesktopHost, IpcServer, JournalStore};

use crate::catalog_sync::{HostCatalogRuntime, try_handle_catalog_ipc};
use crate::cursor_sync::{
    HostCursorRuntime, cursor_status_response, handle_export_cursor_pack,
    handle_import_cursor_pack, handle_restore_default_cursors,
};
use crate::event_loop::FrameWaitHint;
use crate::ipc_center_handlers::{
    handle_add_tab, handle_apply_first_run_preset, handle_get_box_details, handle_remove_tab,
    handle_rename_tab, handle_set_active_tab, handle_set_autostart, handle_update_box_settings,
    handle_update_config, handle_update_tab_settings,
};
use crate::ipc_doc_handlers::{
    handle_cleanup_missing, handle_clear_safe_mode, handle_create_box, handle_create_snapshot,
    handle_delete_box, handle_quick_create_box, handle_reload_config, handle_restore_defaults,
    handle_restore_snapshot, handle_set_icons_visible, handle_update_box_layout,
    list_boxes_response, list_snapshots_response,
};
use crate::theme_sync::{HostThemeRuntime, try_handle_theme_ipc};
use crate::wallpaper_sync::{
    HostWallpaperRuntime, handle_import_wallpaper_paths, handle_next_wallpaper_slide,
    wallpaper_status_response,
};
use crate::widget_sync::{HostWidgetRuntime, try_handle_widget_ipc};

/// Runtime document, configuration, Safe Mode, and IPC state owned on `--host`'s UI thread.
pub struct HostRuntimeContext {
    /// OS PID of this `--host` instance.
    pub host_pid: u32,
    /// Whether Safe Mode is currently engaged.
    pub safe_mode: bool,
    /// Optional human-readable Safe Mode reason.
    pub safe_mode_reason: Option<String>,
    /// Crash count observed in the configured sliding window.
    pub recent_crash_count: u32,
    /// Resolved storage paths (`portable.flag` or `%LOCALAPPDATA%`).
    pub paths: StoragePaths,
    /// Active validated `config.toml`.
    pub config: Config,
    /// Active validated `motion.toml`.
    pub motion: MotionConfig,
    /// Pure workspace document.
    pub doc: DesktopDocument,
    /// Optional embedded `redb` store.
    pub store: Option<RedbStore>,
    /// Debounced persistence scheduler (`<= 1 per >= 10s`).
    pub persistence: DebouncedPersistence,
    /// Whether native desktop icons are currently hidden by `--host`.
    pub desktop_icons_hidden: bool,
    /// Whether desktop boxes are currently visible (toggleable via hotkey/tray/double-click).
    pub boxes_visible: bool,
    /// Set to `true` when `IpcRequest::Shutdown` or OS close arrives.
    pub shutdown_requested: bool,
    /// Last config validation error observed on reload.
    pub last_config_error: Option<String>,
    /// Last `motion.toml` validation error observed on reload.
    pub last_motion_error: Option<String>,
    /// Last store recovery notice.
    pub last_store_notice: Option<String>,
    /// OS build string for diagnostic reports.
    pub os_build: String,
    /// Live rotating log level handle.
    pub log_level_handle: Option<LogLevelHandle>,
    /// Count of local crash/panic dump files in `logs_dir`.
    pub dump_file_count: usize,
    /// Flag indicating box layout/windows need re-sync.
    pub layout_dirty: bool,
    /// Flag indicating portal/inbox watches and reconciliation should rescan.
    pub rescan_requested: bool,
    /// Queued unsolicited events to broadcast to `--center`.
    pub pending_events: Vec<IpcEvent>,
    /// Registry entry name for per-user autostart (`PRODUCT_NAME`).
    pub autostart_entry_name: String,
    /// Command line written when per-user autostart is enabled.
    pub autostart_command: Option<String>,
    /// Platform autostart manager (`HKCU\...\Run` or mock in tests).
    pub autostart_mgr: Option<Box<dyn AutostartManager>>,
    /// Latest frame scheduling hint from the animation/render coordinator.
    pub frame_wait_hint: FrameWaitHint,
    /// Resident local wallpaper engine runtime state (`M2.2`).
    pub wallpaper: HostWallpaperRuntime,
    /// Resident custom cursor engine runtime state (`M2.3`).
    pub cursors: HostCursorRuntime,
    /// Resident `.deskrtheme` and personalization runtime state (`M2.4`).
    pub themes: HostThemeRuntime,
    /// Resident single-process widget host runtime state (`M3`).
    pub widgets: HostWidgetRuntime,
    /// Resident on-demand online catalog download coordinator (`Phase 2`).
    pub catalog: HostCatalogRuntime,
}

/// Drains and executes all pending IPC frames from `server`, broadcasting queued events.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pending_ipc(
    ctx: &mut HostRuntimeContext,
    server: &mut dyn IpcServer,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    crash_store: &dyn CrashHistoryStore,
    now_mono: Duration,
    now_epoch_secs: u64,
) {
    for pending in server.drain_frames() {
        let (req_id, resp) = match decode_wire_frame(&pending.frame_bytes) {
            Ok(env) => match env.payload {
                IpcPayload::Request(req) => {
                    let r = handle_ipc_request(
                        ctx,
                        req,
                        host,
                        journal_store,
                        journal,
                        crash_store,
                        now_mono,
                        now_epoch_secs,
                    );
                    (env.request_id, r)
                }
                _ => (
                    env.request_id,
                    err_resp(IpcErrorCode::Validation, "expected IpcRequest"),
                ),
            },
            Err(e) => (0, err_resp(IpcErrorCode::Validation, &e.to_string())),
        };
        if let Ok(encoded) = encode_wire_frame(&IpcEnvelope::response(req_id, resp)) {
            let _ = pending.respond(encoded);
        }
    }

    for ev in ctx.pending_events.drain(..) {
        if let Ok(encoded) = encode_wire_frame(&IpcEnvelope::event(ev)) {
            let _ = server.broadcast_event_frame(encoded);
        }
    }
}

/// Executes a single validated [`IpcRequest`] against `ctx` and returns the [`IpcResponse`].
#[allow(clippy::too_many_arguments)]
pub fn handle_ipc_request(
    ctx: &mut HostRuntimeContext,
    req: IpcRequest,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    crash_store: &dyn CrashHistoryStore,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    match req {
        IpcRequest::Hello { .. } => IpcResponse::Welcome {
            server_version: PROTOCOL_VERSION,
            host_pid: ctx.host_pid,
            safe_mode: ctx.safe_mode,
        },
        IpcRequest::Ping => IpcResponse::Pong,
        IpcRequest::GetHostStatus => host_status_response(ctx),
        IpcRequest::GetDiagnostics => diagnostics_response(ctx),
        IpcRequest::GetDiagnosticReport => IpcResponse::DiagnosticReport {
            text: build_report_text(ctx),
        },
        IpcRequest::ClearSafeMode => handle_clear_safe_mode(ctx, crash_store),
        IpcRequest::ListBoxes => list_boxes_response(ctx),
        IpcRequest::CreateBox { title, placement } => {
            handle_create_box(ctx, &title, placement, now_mono)
        }
        IpcRequest::UpdateBoxLayout { box_id, placement } => {
            handle_update_box_layout(ctx, box_id, placement, now_mono)
        }
        IpcRequest::DeleteBox { box_id } => {
            handle_delete_box(ctx, box_id, now_mono, now_epoch_secs)
        }
        IpcRequest::CleanupMissingItems { scope } => {
            handle_cleanup_missing(ctx, scope, now_mono, now_epoch_secs)
        }
        IpcRequest::CreateSnapshot { name } => handle_create_snapshot(ctx, &name, now_epoch_secs),
        IpcRequest::ListSnapshots => list_snapshots_response(ctx),
        IpcRequest::RestoreSnapshot { snapshot_id } => {
            handle_restore_snapshot(ctx, snapshot_id, now_mono, now_epoch_secs)
        }
        IpcRequest::ReloadConfig => handle_reload_config(ctx),
        IpcRequest::SetDesktopIconsVisible { visible } => {
            handle_set_icons_visible(ctx, host, journal_store, journal, visible)
        }
        IpcRequest::RestoreDefaults => handle_restore_defaults(ctx, journal_store, journal),
        IpcRequest::Shutdown => {
            ctx.shutdown_requested = true;
            IpcResponse::Ack
        }
        other => handle_center_and_settings_ipc(
            ctx,
            other,
            journal_store,
            journal,
            now_mono,
            now_epoch_secs,
        ),
    }
}

fn handle_center_and_settings_ipc(
    ctx: &mut HostRuntimeContext,
    req: IpcRequest,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    if let Some(resp) = try_handle_theme_ipc(ctx, &req, now_mono) {
        return resp;
    }
    if let Some(resp) = try_handle_widget_ipc(ctx, &req, now_mono) {
        return resp;
    }
    if let Some(resp) = try_handle_catalog_ipc(ctx, &req) {
        return resp;
    }
    match req {
        IpcRequest::SetAutostart { enabled } => {
            handle_set_autostart(ctx, enabled, journal_store, journal)
        }
        IpcRequest::GetConfig => IpcResponse::Config(Box::new(ctx.config.clone())),
        IpcRequest::UpdateConfig(cfg) => {
            handle_update_config(ctx, *cfg, journal_store, journal, now_mono)
        }
        IpcRequest::GetBoxDetails(box_id) => handle_get_box_details(ctx, box_id),
        IpcRequest::SetBoxesVisible { visible } => {
            ctx.boxes_visible = visible;
            ctx.layout_dirty = true;
            IpcResponse::Ack
        }
        IpcRequest::ToggleBoxesVisible => {
            ctx.boxes_visible = !ctx.boxes_visible;
            ctx.layout_dirty = true;
            IpcResponse::Ack
        }
        IpcRequest::QuickCreateBox => handle_quick_create_box(ctx, now_mono),
        IpcRequest::ApplyFirstRunPreset {
            auto_organize,
            theme_mode,
            locale,
        } => handle_apply_first_run_preset(ctx, auto_organize, theme_mode, &locale, now_mono),
        IpcRequest::GetWallpaperStatus => wallpaper_status_response(ctx),
        IpcRequest::NextWallpaperSlide => {
            handle_next_wallpaper_slide(ctx, journal_store, journal, now_mono)
        }
        IpcRequest::ImportWallpaperPaths { paths } => handle_import_wallpaper_paths(ctx, paths),
        IpcRequest::GetCursorStatus => cursor_status_response(ctx),
        IpcRequest::ImportCursorPack { path } => handle_import_cursor_pack(ctx, &path),
        IpcRequest::ExportCursorPack { dest_dir } => {
            handle_export_cursor_pack(ctx, &dest_dir, ctx.config.appearance.custom_accent_rgb)
        }
        IpcRequest::RestoreDefaultCursors => {
            handle_restore_default_cursors(ctx, journal_store, journal)
        }
        other => dispatch_box_tab_ipc(ctx, other, now_mono, now_epoch_secs),
    }
}

fn dispatch_box_tab_ipc(
    ctx: &mut HostRuntimeContext,
    req: IpcRequest,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    match req {
        IpcRequest::UpdateBoxSettings {
            box_id,
            title,
            frozen,
            title_visibility,
            opacity,
            away_opacity,
            color_rgb,
            title_font_family,
            title_font_size_dip,
            auto_rollup,
        } => handle_update_box_settings(
            ctx,
            box_id,
            &title,
            frozen,
            BoxAppearance {
                title_visibility,
                opacity,
                away_opacity,
                color_rgb,
                title_font_family,
                title_font_size_dip,
                auto_rollup,
            },
            now_mono,
        ),
        IpcRequest::UpdateTabSettings {
            tab_id,
            sort,
            view,
            source,
        } => handle_update_tab_settings(ctx, tab_id, sort, view, source, now_mono),
        IpcRequest::AddTab {
            box_id,
            name,
            source,
        } => handle_add_tab(ctx, box_id, &name, source, now_mono),
        IpcRequest::RemoveTab { box_id, tab_id } => {
            handle_remove_tab(ctx, box_id, tab_id, now_mono, now_epoch_secs)
        }
        IpcRequest::SetActiveTab { box_id, tab_id } => {
            handle_set_active_tab(ctx, box_id, tab_id, now_mono)
        }
        IpcRequest::RenameTab {
            box_id,
            tab_id,
            name,
        } => handle_rename_tab(ctx, box_id, tab_id, &name, now_mono),
        _ => err_resp(IpcErrorCode::Validation, "unsupported IPC request"),
    }
}

fn host_status_response(ctx: &HostRuntimeContext) -> IpcResponse {
    IpcResponse::HostStatus(HostStatusInfo {
        host_pid: ctx.host_pid,
        safe_mode: ctx.safe_mode,
        safe_mode_reason: ctx.safe_mode_reason.clone(),
        recent_crash_count: ctx.recent_crash_count,
        locale: ctx.config.general.locale.clone(),
        desktop_icons_hidden: ctx.desktop_icons_hidden,
        box_count: ctx.doc.state().boxes.len(),
    })
}

fn diagnostics_response(ctx: &HostRuntimeContext) -> IpcResponse {
    IpcResponse::Diagnostics(DiagnosticsInfo {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        is_portable: ctx.paths.is_portable,
        data_dir: ctx.paths.root_dir.to_string_lossy().to_string(),
        logs_dir: ctx.paths.logs_dir.to_string_lossy().to_string(),
        last_config_error: ctx.last_config_error.clone(),
        last_store_notice: ctx.last_store_notice.clone(),
        xaml_styler: ctx.themes.xaml_status.clone(),
    })
}

fn build_report_text(ctx: &HostRuntimeContext) -> String {
    let tail = read_recent_warn_error_lines(&ctx.paths.logs_dir, 20);
    let tab_count: usize = ctx.doc.state().boxes.iter().map(|b| b.tabs.len()).sum();
    let cfg_status = ctx.last_config_error.as_deref().unwrap_or("valid");
    let motion_status = ctx.last_motion_error.as_deref().unwrap_or("valid");
    let journal_status = if ctx.desktop_icons_hidden {
        "active (icons hidden)"
    } else {
        "active (icons visible)"
    };
    let user_profile = std::env::var("USERPROFILE").ok();
    let username = std::env::var("USERNAME").ok();
    let local_app_data = std::env::var("LOCALAPPDATA").ok();
    build_diagnostic_report(&DiagnosticInput {
        product_version: env!("CARGO_PKG_VERSION"),
        os_build: &ctx.os_build,
        is_portable: ctx.paths.is_portable,
        safe_mode: ctx.safe_mode,
        safe_mode_reason: ctx.safe_mode_reason.as_deref(),
        recent_crash_count: ctx.recent_crash_count,
        config_status: cfg_status,
        motion_status,
        journal_status,
        box_count: ctx.doc.state().boxes.len(),
        tab_count,
        item_count: ctx.doc.state().items.len(),
        dump_file_count: ctx.dump_file_count,
        log_tail: &tail,
        user_profile: user_profile.as_deref(),
        username: username.as_deref(),
        local_app_data: local_app_data.as_deref(),
    })
}

pub(crate) fn err_resp(code: IpcErrorCode, msg: &str) -> IpcResponse {
    IpcResponse::Error {
        code,
        message: msg.to_owned(),
    }
}
