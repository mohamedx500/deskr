//! IPC request dispatch and status/diagnostics projection inside `--host`.

use std::time::Duration;

use deskr_core::{
    Config, DesktopDocument, DiagnosticInput, MotionConfig, StateJournal, StoragePaths,
    build_diagnostic_report,
};
use deskr_features::logging::{LogLevelHandle, read_recent_warn_error_lines};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::store::RedbStore;
use deskr_ipc::{
    DiagnosticsInfo, HostStatusInfo, IpcEnvelope, IpcErrorCode, IpcEvent, IpcPayload, IpcRequest,
    IpcResponse, PROTOCOL_VERSION, decode_wire_frame, encode_wire_frame,
};
use deskr_platform::{CrashHistoryStore, DesktopHost, IpcServer, JournalStore};

use crate::ipc_doc_handlers::{
    handle_cleanup_missing, handle_clear_safe_mode, handle_create_box, handle_create_snapshot,
    handle_delete_box, handle_reload_config, handle_restore_defaults, handle_restore_snapshot,
    handle_set_icons_visible, handle_update_box_layout, list_boxes_response,
    list_snapshots_response,
};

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
    /// Set to `true` when `IpcRequest::Shutdown` or OS close arrives.
    pub shutdown_requested: bool,
    /// Last config validation error observed on reload.
    pub last_config_error: Option<String>,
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
    /// Queued unsolicited events to broadcast to `--center`.
    pub pending_events: Vec<IpcEvent>,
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
        IpcRequest::SetAutostart { enabled } => {
            ctx.config.general.autostart = enabled;
            IpcResponse::Ack
        }
        IpcRequest::RestoreDefaults => handle_restore_defaults(ctx, journal_store, journal),
        IpcRequest::Shutdown => {
            ctx.shutdown_requested = true;
            IpcResponse::Ack
        }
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
    })
}

fn build_report_text(ctx: &HostRuntimeContext) -> String {
    let tail = read_recent_warn_error_lines(&ctx.paths.logs_dir, 20);
    let tab_count: usize = ctx.doc.state().boxes.iter().map(|b| b.tabs.len()).sum();
    let cfg_status = ctx.last_config_error.as_deref().unwrap_or("valid");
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
        motion_status: "valid",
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
