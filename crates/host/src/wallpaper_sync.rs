//! Host-side local wallpaper engine synchronization, IPC handlers, and session restore (`M2.2`).

use std::path::{Component, PathBuf};
use std::time::Duration;

use deskr_core::{StateJournal, WallpaperMode};
use deskr_features::wallpaper_engine::{
    WallpaperEngine, WallpaperPauseReason, WallpaperRuntimeEnv, discover_slideshow_candidates,
    import_wallpaper_paths, restore_journaled_wallpaper,
};
use deskr_ipc::{IpcErrorCode, IpcEvent, IpcResponse, WallpaperStatusInfo};
use deskr_platform::{JournalStore, WallpaperManager};

use crate::autostart_sync::persist_config_atomic;
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};
use crate::lifecycle_handlers::{HostLifecycleState, LifecycleSurfaceAdapter};

/// Resident `--host` wallpaper runtime state (`0` overhead when `WallpaperMode::Disabled`).
#[derive(Default)]
pub struct HostWallpaperRuntime {
    /// Event-driven local wallpaper feature state machine.
    pub engine: WallpaperEngine,
    /// Platform `IDesktopWallpaper` manager (`None` in pure unit tests unless injected).
    pub manager: Option<Box<dyn WallpaperManager>>,
    /// Optional default Pictures folder used when `ImportWallpaperPaths` has empty `paths`.
    pub default_pictures_dir: Option<PathBuf>,
    /// True when config, IPC, or lifecycle transitions require re-evaluating wallpaper state.
    pub dirty: bool,
    /// Next coalesced schedule deadline in ms (`None` when disabled, static, on-login, or paused).
    pub next_deadline_ms: Option<u32>,
}

fn sync_live_surface(
    ctx: &HostRuntimeContext,
    lifecycle: &HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    paused: bool,
) {
    let root = lifecycle.hierarchy.as_ref().map(|h| h.desktop_root_hwnd);
    adapter.sync_live_wallpaper(
        &ctx.config.wallpaper,
        paused,
        ctx.safe_mode,
        root,
        &lifecycle.monitors,
    );
}

fn build_wallpaper_env(
    safe_mode: bool,
    mode: WallpaperMode,
    lifecycle: &HostLifecycleState,
    mgr: &dyn WallpaperManager,
) -> WallpaperRuntimeEnv {
    let probe = if mode == WallpaperMode::Disabled {
        Default::default()
    } else {
        mgr.probe_pause_state()
    };
    WallpaperRuntimeEnv {
        safe_mode,
        suspended: lifecycle.suspended,
        session_locked: lifecycle.session_locked,
        in_secure_desktop: lifecycle.in_secure_desktop,
        is_remote: lifecycle.is_remote,
        display_off: lifecycle.display_off,
        battery_saver_event: lifecycle.battery_saver,
        probe,
    }
}

pub(crate) fn sync_host_wallpaper(
    ctx: &mut HostRuntimeContext,
    lifecycle: &HostLifecycleState,
    adapter: &mut dyn LifecycleSurfaceAdapter,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    now_mono: Duration,
    force_check: bool,
) {
    if ctx.config.wallpaper.mode == WallpaperMode::Disabled
        && ctx.wallpaper.engine.state() == deskr_features::FeatureState::Disabled
        && !journal
            .wallpaper
            .as_ref()
            .is_some_and(|w| w.modified_by_deskr)
    {
        sync_live_surface(ctx, lifecycle, adapter, true);
        ctx.wallpaper.dirty = false;
        ctx.wallpaper.next_deadline_ms = None;
        return;
    }
    if !ctx.wallpaper.dirty && !force_check && ctx.wallpaper.next_deadline_ms.is_none() {
        return;
    }
    ctx.wallpaper.dirty = false;
    let safe_mode = ctx.safe_mode;
    let mode = ctx.config.wallpaper.mode;
    let Some(ref mut mgr) = ctx.wallpaper.manager else {
        ctx.wallpaper.next_deadline_ms = None;
        return;
    };
    let env = build_wallpaper_env(safe_mode, mode, lifecycle, mgr.as_ref());
    if let Ok(changed) = ctx.wallpaper.engine.sync_and_step(
        &ctx.config.wallpaper,
        &env,
        now_mono,
        mgr.as_mut(),
        journal_store,
        journal,
    ) && changed
    {
        adapter.on_wallpaper_changed();
    }
    let wt = mgr.local_wall_time();
    ctx.wallpaper.next_deadline_ms =
        ctx.wallpaper
            .engine
            .next_deadline_ms(&ctx.config.wallpaper, now_mono, wt);
    let paused = ctx.wallpaper.engine.pause_reason().is_some();
    sync_live_surface(ctx, lifecycle, adapter, paused);
}

pub(crate) fn wallpaper_status_response(ctx: &HostRuntimeContext) -> IpcResponse {
    let candidate_count = if ctx.wallpaper.engine.state() != deskr_features::FeatureState::Disabled
        && !ctx.wallpaper.dirty
    {
        ctx.wallpaper.engine.candidate_count()
    } else if ctx.config.wallpaper.slideshow_folders.is_empty()
        && ctx.config.wallpaper.imported_images.is_empty()
    {
        0
    } else {
        discover_slideshow_candidates(&ctx.config.wallpaper).len()
    };
    IpcResponse::WallpaperStatus(WallpaperStatusInfo {
        mode: ctx.config.wallpaper.mode,
        paused_reason: ctx
            .wallpaper
            .engine
            .pause_reason()
            .map(WallpaperPauseReason::as_str)
            .map(str::to_owned),
        candidate_count,
        active_monitors: ctx.wallpaper.engine.active_monitors().to_vec(),
    })
}

pub(crate) fn handle_next_wallpaper_slide(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    now_mono: Duration,
) -> IpcResponse {
    let Some(ref mut mgr) = ctx.wallpaper.manager else {
        return IpcResponse::Ack;
    };
    match ctx.wallpaper.engine.advance_next_slide(
        &ctx.config.wallpaper,
        now_mono,
        mgr.as_mut(),
        journal_store,
        journal,
    ) {
        Ok(_) => {
            ctx.wallpaper.dirty = true;
            ctx.layout_dirty = true;
            IpcResponse::Ack
        }
        Err(e) => err_resp(IpcErrorCode::Internal, &e.to_string()),
    }
}

pub(crate) fn handle_import_wallpaper_paths(
    ctx: &mut HostRuntimeContext,
    raw_paths: Vec<String>,
) -> IpcResponse {
    if raw_paths.iter().any(|raw| {
        std::path::Path::new(raw)
            .components()
            .any(|c| c == Component::ParentDir)
    }) {
        return err_resp(
            IpcErrorCode::Validation,
            "wallpaper path must not contain '..'",
        );
    }
    let resolved: Vec<PathBuf> = if raw_paths.is_empty() {
        ctx.wallpaper.default_pictures_dir.iter().cloned().collect()
    } else {
        raw_paths.into_iter().map(PathBuf::from).collect()
    };
    let _added = import_wallpaper_paths(&mut ctx.config.wallpaper, &resolved);
    if let Err(e) = persist_config_atomic(&ctx.config, &ctx.paths.config_toml) {
        return err_resp(IpcErrorCode::Internal, &e);
    }
    ctx.wallpaper.dirty = true;
    ctx.pending_events.push(IpcEvent::ConfigReloaded {
        locale_changed: false,
    });
    wallpaper_status_response(ctx)
}

pub(crate) fn restore_host_wallpaper(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) {
    if let Some(ref mut mgr) = ctx.wallpaper.manager {
        let _ = restore_journaled_wallpaper(mgr.as_mut(), journal_store, journal);
    } else if let Some(ref mut snap) = journal.wallpaper {
        snap.modified_by_deskr = false;
        let _ = journal_store.save(journal);
    }
}

#[cfg(test)]
#[path = "wallpaper_sync_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "wallpaper_sync_idle_tests.rs"]
mod idle_tests;
