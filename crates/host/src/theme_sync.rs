//! Resident `--host` `.deskrtheme` bundle IPC and user-mode personalization sync (`M2.4`).

use std::path::Path;
use std::time::Duration;

use deskr_core::StateJournal;
use deskr_features::theme_engine::{
    ThemeEngine, apply_theme_by_id, can_revert_theme, export_deskrtheme_file,
    import_deskrtheme_file, list_available_themes, restore_journaled_personalization,
    revert_last_theme,
};
use deskr_ipc::{IpcErrorCode, IpcEvent, IpcRequest, IpcResponse, ThemeStatusInfo};
use deskr_platform::{JournalStore, PersonalizationManager};

use crate::autostart_sync::persist_config_atomic;
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};

/// Resident theme & personalization runtime state owned on `--host`'s UI thread (`M2.4`).
#[derive(Default)]
pub struct HostThemeRuntime {
    /// Pure `Feature` state machine.
    pub engine: ThemeEngine,
    /// Platform user-mode personalization adapter (`None` in dry-run/mock tests).
    pub manager: Option<Box<dyn PersonalizationManager>>,
    /// Set when personalization config or Safe Mode changes.
    pub dirty: bool,
}

/// Synchronizes `[themes.personalization]` via `ctx.themes.manager`.
pub fn sync_host_personalization(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    if !ctx.themes.dirty {
        return;
    }
    ctx.themes.dirty = false;
    let Some(mgr) = ctx.themes.manager.as_deref_mut() else {
        return;
    };
    if let Err(err) = ctx.themes.engine.sync_personalization(
        &ctx.config.themes.personalization,
        ctx.safe_mode,
        mgr,
        journal_store,
        journal,
    ) {
        tracing::warn!(error = %err, "personalization sync failed");
    }
}

/// Restores journaled personalization on `--restore-defaults`.
pub fn restore_host_personalization(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    if let Some(mgr) = ctx.themes.manager.as_deref_mut() {
        let _ = restore_journaled_personalization(mgr, journal_store, journal);
    }
    ctx.themes.engine.reset_applied();
}

/// Builds `IpcResponse::ThemeStatus` from `ctx`.
#[must_use]
pub(crate) fn theme_status_response(ctx: &HostRuntimeContext) -> IpcResponse {
    let available_themes = list_available_themes(&ctx.paths.themes_dir)
        .into_iter()
        .map(|m| (m.id, m.name))
        .collect();
    IpcResponse::ThemeStatus(ThemeStatusInfo {
        active_theme_id: ctx.config.themes.active_theme_id.clone(),
        can_revert: can_revert_theme(&ctx.paths.themes_dir),
        available_themes,
    })
}

pub(crate) fn try_handle_theme_ipc(
    ctx: &mut HostRuntimeContext,
    req: &IpcRequest,
    now_mono: Duration,
) -> Option<IpcResponse> {
    match req {
        IpcRequest::GetThemeStatus => Some(theme_status_response(ctx)),
        IpcRequest::ApplyTheme { theme_id } => Some(handle_apply_theme(ctx, theme_id, now_mono)),
        IpcRequest::RevertTheme => Some(handle_revert_theme(ctx, now_mono)),
        IpcRequest::ImportThemeBundle { path } => Some(handle_import_theme(ctx, path, now_mono)),
        IpcRequest::ExportThemeBundle { out_path } => Some(handle_export_theme(ctx, out_path)),
        _ => None,
    }
}

fn handle_apply_theme(
    ctx: &mut HostRuntimeContext,
    theme_id: &str,
    now_mono: Duration,
) -> IpcResponse {
    match apply_theme_by_id(
        theme_id,
        &mut ctx.config,
        &mut ctx.doc,
        &ctx.paths.themes_dir,
    ) {
        Ok(_) => finalize_theme_mutation(ctx, now_mono),
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

fn handle_revert_theme(ctx: &mut HostRuntimeContext, now_mono: Duration) -> IpcResponse {
    match revert_last_theme(&mut ctx.config, &mut ctx.doc, &ctx.paths.themes_dir) {
        Ok(_) => finalize_theme_mutation(ctx, now_mono),
        Err(e) => err_resp(IpcErrorCode::Internal, &e.to_string()),
    }
}

fn handle_import_theme(
    ctx: &mut HostRuntimeContext,
    path: &str,
    now_mono: Duration,
) -> IpcResponse {
    match import_deskrtheme_file(Path::new(path), &ctx.paths.themes_dir) {
        Ok(manifest) => handle_apply_theme(ctx, &manifest.id, now_mono),
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

fn handle_export_theme(ctx: &HostRuntimeContext, out_path: &str) -> IpcResponse {
    let target = (!out_path.trim().is_empty()).then(|| Path::new(out_path));
    match export_deskrtheme_file(&ctx.config, &ctx.paths.themes_dir, target) {
        Ok(p) => IpcResponse::ThemeExported {
            path: p.to_string_lossy().into_owned(),
        },
        Err(e) => err_resp(IpcErrorCode::Internal, &e.to_string()),
    }
}

fn finalize_theme_mutation(ctx: &mut HostRuntimeContext, now_mono: Duration) -> IpcResponse {
    if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
        return err_resp(IpcErrorCode::Internal, &e);
    }
    ctx.persistence.mark_dirty(now_mono);
    ctx.layout_dirty = true;
    ctx.wallpaper.dirty = true;
    ctx.cursors.dirty = true;
    ctx.themes.dirty = true;
    ctx.pending_events.push(IpcEvent::ConfigReloaded {
        locale_changed: false,
    });
    ctx.pending_events.push(IpcEvent::WorkspaceChanged);
    theme_status_response(ctx)
}

#[cfg(test)]
#[path = "theme_sync_tests.rs"]
mod tests;
