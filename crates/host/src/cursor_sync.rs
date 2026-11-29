//! Resident `--host` custom cursor synchronization, pack import/export, and default restore (`M2.3`).

use std::path::Path;

use deskr_core::StateJournal;
use deskr_features::cursor_engine::{
    CursorEngine, export_cursor_pack_dir, import_cursor_pack_dir, list_installed_pack_ids,
    restore_journaled_cursors,
};
use deskr_ipc::{CursorStatusInfo, IpcErrorCode, IpcResponse};
use deskr_platform::{CursorManager, JournalStore};

use crate::autostart_sync::persist_config_atomic;
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};

/// Resident custom cursor engine state owned on `--host`'s UI thread (`M2.3`).
#[derive(Default)]
pub struct HostCursorRuntime {
    /// Pure `Feature` state machine.
    pub engine: CursorEngine,
    /// Platform `HKCU\Control Panel\Cursors` + `--worker` adapter (`None` in dry-run/mock tests).
    pub manager: Option<Box<dyn CursorManager>>,
    /// Set when config, Safe Mode, or accent color changes.
    pub dirty: bool,
}

/// Synchronizes configured custom cursors via `ctx.cursors.manager`.
pub fn sync_host_cursors(
    ctx: &mut HostRuntimeContext,
    accent_rgb: u32,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    if !ctx.cursors.dirty {
        return;
    }
    ctx.cursors.dirty = false;
    let Some(mgr) = ctx.cursors.manager.as_deref_mut() else {
        return;
    };
    let fg_exe = (!ctx.config.cursors.per_app_profiles.is_empty())
        .then(|| mgr.foreground_process_name())
        .flatten();
    if let Err(err) = ctx.cursors.engine.sync_and_apply_for_app(
        &ctx.config.cursors,
        ctx.safe_mode,
        accent_rgb,
        &ctx.paths.cursors_dir,
        fg_exe.as_deref(),
        mgr,
        journal_store,
        journal,
    ) {
        tracing::warn!(error = %err, "cursor engine sync failed");
    }
}

/// Restores journaled cursors on `--restore-defaults` or `RestoreDefaultCursors` IPC.
pub fn restore_host_cursors(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    if let Some(mgr) = ctx.cursors.manager.as_deref_mut() {
        let _ = restore_journaled_cursors(mgr, journal_store, journal);
    }
    ctx.cursors.engine.reset_applied();
}

/// Builds `IpcResponse::CursorStatus` from `ctx`.
#[must_use]
pub(crate) fn cursor_status_response(ctx: &HostRuntimeContext) -> IpcResponse {
    let available_packs = list_installed_pack_ids(&ctx.paths.cursors_dir);
    IpcResponse::CursorStatus(CursorStatusInfo {
        enabled: ctx.config.cursors.enabled && !ctx.safe_mode,
        active_pack: ctx.config.cursors.active_pack.clone(),
        size_px: ctx.config.cursors.size_px,
        available_packs,
        override_count: ctx.config.cursors.per_role_overrides.len(),
        click_ripple_enabled: ctx.config.cursors.click_ripple_enabled,
        spotlight_enabled: ctx.config.cursors.spotlight_enabled,
    })
}

pub(crate) fn handle_import_cursor_pack(ctx: &mut HostRuntimeContext, path: &str) -> IpcResponse {
    match import_cursor_pack_dir(Path::new(path), &ctx.paths.cursors_dir) {
        Ok(manifest) => {
            ctx.config.cursors.active_pack = manifest.id;
            ctx.config.cursors.enabled = true;
            if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
                return err_resp(IpcErrorCode::Internal, &e);
            }
            ctx.cursors.dirty = true;
            cursor_status_response(ctx)
        }
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

pub(crate) fn handle_export_cursor_pack(
    ctx: &HostRuntimeContext,
    dest_dir: &str,
    accent_rgb: u32,
) -> IpcResponse {
    let target = if dest_dir.trim().is_empty() {
        ctx.paths.cursors_dir.join("exports")
    } else {
        Path::new(dest_dir).to_path_buf()
    };
    match export_cursor_pack_dir(
        &ctx.config.cursors,
        &ctx.paths.cursors_dir,
        accent_rgb,
        &target,
    ) {
        Ok(out) => IpcResponse::CursorPackExported {
            path: out.to_string_lossy().into_owned(),
        },
        Err(e) => err_resp(IpcErrorCode::Internal, &e.to_string()),
    }
}

pub(crate) fn handle_restore_default_cursors(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> IpcResponse {
    restore_host_cursors(ctx, journal_store, journal);
    ctx.config.cursors.enabled = false;
    ctx.config.cursors.per_role_overrides.clear();
    if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
        return err_resp(IpcErrorCode::Internal, &e);
    }
    cursor_status_response(ctx)
}
