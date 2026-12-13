//! Document, snapshot, config reload, and OS-restoration handlers for `--host` IPC.

use std::fs;
use std::time::Duration;

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{
    BoxId, BoxPlacement, CleanupScope, ConfigChangeMask, ConfigHotReload, MotionHotReload,
    SnapshotId, StateJournal,
};
use deskr_ipc::{BoxSummary, IpcErrorCode, IpcEvent, IpcResponse, SnapshotSummary};
use deskr_platform::{CrashHistoryStore, DesktopHost, JournalStore};

use crate::autostart_sync::{persist_config_atomic, restore_autostart_journal};
use crate::ipc_dispatch::{HostRuntimeContext, err_resp};

pub(crate) fn handle_clear_safe_mode(
    ctx: &mut HostRuntimeContext,
    crash_store: &dyn CrashHistoryStore,
) -> IpcResponse {
    match crash_store.load_recoverable() {
        Ok(mut hist) => {
            hist.clear_safe_mode();
            if let Err(e) = crash_store.save(&hist) {
                return err_resp(IpcErrorCode::Internal, &e.to_string());
            }
            ctx.safe_mode = false;
            ctx.safe_mode_reason = None;
            ctx.recent_crash_count = 0;
            ctx.layout_dirty = true;
            ctx.rescan_requested = true;
            ctx.wallpaper.dirty = true;
            ctx.cursors.dirty = true;
            ctx.themes.dirty = true;
            ctx.widgets.dirty = true;
            ctx.pending_events.push(IpcEvent::ConfigReloaded {
                locale_changed: false,
            });
            IpcResponse::Ack
        }
        Err(e) => err_resp(IpcErrorCode::Internal, &e.to_string()),
    }
}

pub(crate) fn list_boxes_response(ctx: &HostRuntimeContext) -> IpcResponse {
    let summaries = ctx
        .doc
        .state()
        .boxes
        .iter()
        .map(|b| BoxSummary {
            id: b.id,
            title: b.title.clone(),
            active_tab: b.active_tab,
            tab_count: b.tabs.len(),
            item_count: b.tabs.iter().map(|t| t.item_ids.len()).sum(),
            placement: ctx.doc.state().default_layouts.get(&b.id).cloned(),
            auto_rollup: b.auto_rollup,
            title_visibility: b.title_visibility,
            opacity: b.opacity,
            away_opacity: b.away_opacity,
            color_rgb: b.color_rgb,
            tab_names: b.tabs.iter().map(|t| t.name.clone()).collect(),
        })
        .collect();
    IpcResponse::Boxes(summaries)
}

pub(crate) fn handle_create_box(
    ctx: &mut HostRuntimeContext,
    title: &str,
    placement: BoxPlacement,
    now_mono: Duration,
) -> IpcResponse {
    let default_app = ctx.config.appearance.default_box_appearance();
    match ctx
        .doc
        .create_box_with_appearance(title, "Main", placement, default_app)
    {
        Ok((box_id, tab_id)) => {
            ctx.boxes_visible = true;
            if !ctx.config.general.hide_desktop_icons
                && !ctx.config.general.unboxed_icons_stay_visible
            {
                ctx.config.general.hide_desktop_icons = true;
                ctx.config.general.unboxed_icons_stay_visible = true;
                let _ = persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
            }
            ctx.persistence.mark_dirty(now_mono);
            ctx.layout_dirty = true;
            ctx.pending_events.push(IpcEvent::WorkspaceChanged);
            IpcResponse::BoxCreated { box_id, tab_id }
        }
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

pub(crate) fn handle_quick_create_box(
    ctx: &mut HostRuntimeContext,
    now_mono: Duration,
) -> IpcResponse {
    let count = ctx.doc.state().boxes.len();
    let idx = count as f32;
    let placement = BoxPlacement {
        rect_dip: deskr_core::RectDip {
            x: 48.0 + idx * 24.0,
            y: 48.0 + idx * 24.0,
            width: 320.0,
            height: 240.0,
        },
        ..BoxPlacement::default()
    };
    let title = if ctx.config.general.locale.eq_ignore_ascii_case("ar") {
        format!("صندوق جديد {}", count + 1)
    } else {
        format!("New Box {}", count + 1)
    };
    handle_create_box(ctx, &title, placement, now_mono)
}

pub(crate) fn handle_update_box_layout(
    ctx: &mut HostRuntimeContext,
    box_id: BoxId,
    placement: BoxPlacement,
    now_mono: Duration,
) -> IpcResponse {
    let exists = ctx.doc.state().boxes.iter().any(|b| b.id == box_id);
    if !exists {
        return err_resp(IpcErrorCode::NotFound, "box not found");
    }
    if ctx
        .doc
        .state()
        .default_layouts
        .get(&box_id)
        .is_some_and(|p| p.frozen)
    {
        return err_resp(IpcErrorCode::BoxFrozen, "box is frozen");
    }
    if let Err(e) = ctx.doc.set_box_placement(None, box_id, placement) {
        return err_resp(IpcErrorCode::Validation, &e.to_string());
    }
    ctx.persistence.mark_dirty(now_mono);
    ctx.layout_dirty = true;
    ctx.pending_events.push(IpcEvent::WorkspaceChanged);
    IpcResponse::Ack
}

pub(crate) fn handle_delete_box(
    ctx: &mut HostRuntimeContext,
    box_id: BoxId,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    match ctx.doc.delete_box(box_id, now_epoch_secs) {
        Ok(_) => {
            ctx.persistence.mark_dirty(now_mono);
            ctx.layout_dirty = true;
            ctx.pending_events.push(IpcEvent::WorkspaceChanged);
            IpcResponse::Ack
        }
        Err(deskr_core::CoreError::NotFound(_)) => {
            err_resp(IpcErrorCode::NotFound, "box not found")
        }
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

pub(crate) fn handle_cleanup_missing(
    ctx: &mut HostRuntimeContext,
    scope: CleanupScope,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    match ctx.doc.cleanup_missing(scope, now_epoch_secs) {
        Ok((snapshot_id, removed_count)) => {
            ctx.persistence.mark_dirty(now_mono);
            ctx.pending_events.push(IpcEvent::WorkspaceChanged);
            IpcResponse::CleanedMissing {
                snapshot_id,
                removed_count,
            }
        }
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

pub(crate) fn handle_create_snapshot(
    ctx: &mut HostRuntimeContext,
    name: &str,
    now_epoch_secs: u64,
) -> IpcResponse {
    match ctx.doc.create_named_snapshot(name, now_epoch_secs) {
        Ok(snapshot_id) => {
            if let Some(store) = &ctx.store {
                let _ = store.save_document(&ctx.doc);
            }
            IpcResponse::SnapshotCreated { snapshot_id }
        }
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

pub(crate) fn list_snapshots_response(ctx: &HostRuntimeContext) -> IpcResponse {
    let snaps = ctx
        .doc
        .snapshots()
        .iter()
        .map(|s| SnapshotSummary {
            id: s.id,
            created_epoch_secs: s.created_epoch_secs,
            kind: s.kind.clone(),
            box_count: s.state.boxes.len(),
        })
        .collect();
    IpcResponse::Snapshots(snaps)
}

pub(crate) fn handle_restore_snapshot(
    ctx: &mut HostRuntimeContext,
    snapshot_id: SnapshotId,
    now_mono: Duration,
    now_epoch_secs: u64,
) -> IpcResponse {
    match ctx.doc.restore_snapshot(snapshot_id, now_epoch_secs) {
        Ok(_guard_snap_id) => {
            ctx.persistence.mark_dirty(now_mono);
            ctx.layout_dirty = true;
            ctx.pending_events.push(IpcEvent::WorkspaceChanged);
            IpcResponse::Ack
        }
        Err(deskr_core::CoreError::NotFound(_)) => {
            err_resp(IpcErrorCode::NotFound, "snapshot not found")
        }
        Err(e) => err_resp(IpcErrorCode::Validation, &e.to_string()),
    }
}

pub(crate) fn handle_reload_config(ctx: &mut HostRuntimeContext) -> IpcResponse {
    if let Ok(motion_bytes) = fs::read(&ctx.paths.motion_toml) {
        let mut mreload = MotionHotReload::new(ctx.motion.clone(), &[]);
        match mreload.try_reload_bytes(&motion_bytes) {
            Ok(_) => {
                ctx.last_motion_error = None;
                ctx.motion = mreload.current;
                ctx.layout_dirty = true;
            }
            Err(err) => {
                ctx.last_motion_error = Some(err.to_string());
            }
        }
    }
    let Ok(bytes) = fs::read(&ctx.paths.config_toml) else {
        return IpcResponse::Ack;
    };
    let mut reload = ConfigHotReload::new(ctx.config.clone(), &[]);
    match reload.try_reload_bytes(&bytes) {
        Ok(mask) => {
            ctx.last_config_error = None;
            let locale_changed = mask != ConfigChangeMask::default()
                && reload.current.general.locale != ctx.config.general.locale;
            ctx.config = reload.current;
            if let Some(ref handle) = ctx.log_level_handle {
                handle.set_level(ctx.config.logging.level);
            }
            ctx.layout_dirty = true;
            ctx.rescan_requested = true;
            ctx.wallpaper.dirty = true;
            ctx.cursors.dirty = true;
            ctx.themes.dirty = true;
            ctx.pending_events
                .push(IpcEvent::ConfigReloaded { locale_changed });
            IpcResponse::Ack
        }
        Err(err) => {
            let msg = err.to_string();
            ctx.last_config_error = Some(msg.clone());
            err_resp(IpcErrorCode::Validation, &msg)
        }
    }
}

pub(crate) fn handle_set_icons_visible(
    ctx: &mut HostRuntimeContext,
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    visible: bool,
) -> IpcResponse {
    if ctx.safe_mode && !visible {
        return err_resp(
            IpcErrorCode::Validation,
            "cannot hide desktop icons while Safe Mode is active",
        );
    }
    if !visible && (ctx.doc.state().boxes.is_empty() || !ctx.boxes_visible) {
        return IpcResponse::Ack;
    }
    if let Err(e) = host.set_desktop_icons_visible(visible) {
        return err_resp(IpcErrorCode::Internal, &e.to_string());
    }
    ctx.desktop_icons_hidden = !visible;
    ctx.config.general.hide_desktop_icons = !visible;
    if !visible {
        ctx.config.general.unboxed_icons_stay_visible = true;
    }
    let _ = persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
    if let Some(ref mut icons) = journal.desktop_icons {
        icons.modified_by_deskr = !visible;
    }
    let _ = journal_store.save(journal);
    ctx.layout_dirty = true;
    IpcResponse::Ack
}

pub(crate) fn handle_restore_defaults(
    ctx: &mut HostRuntimeContext,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> IpcResponse {
    if let Err(e) = journal_store.restore_defaults() {
        return err_resp(IpcErrorCode::Internal, &e.to_string());
    }
    let entry_name = if ctx.autostart_entry_name.is_empty() {
        PRODUCT_NAME
    } else {
        &ctx.autostart_entry_name
    };
    let _ = restore_autostart_journal(ctx.autostart_mgr.as_deref(), entry_name, journal);
    crate::wallpaper_sync::restore_host_wallpaper(ctx, journal_store, journal);
    crate::cursor_sync::restore_host_cursors(ctx, journal_store, journal);
    crate::theme_sync::restore_host_personalization(ctx, journal_store, journal);
    ctx.desktop_icons_hidden = false;
    ctx.config.general.hide_desktop_icons = false;
    ctx.config.general.unboxed_icons_stay_visible = true;
    ctx.config.general.autostart = false;
    ctx.config.wallpaper.mode = deskr_core::WallpaperMode::Disabled;
    ctx.config.cursors.enabled = false;
    ctx.config.cursors.click_ripple_enabled = false;
    ctx.config.cursors.spotlight_enabled = false;
    ctx.config.themes.personalization.enabled = false;
    ctx.wallpaper.dirty = true;
    ctx.cursors.dirty = true;
    ctx.themes.dirty = true;
    let _ = persist_config_atomic(&ctx.config, &ctx.paths.config_toml);
    if let Some(ref mut icons) = journal.desktop_icons {
        icons.modified_by_deskr = false;
    }
    if let Some(ref mut wp) = journal.wallpaper {
        wp.modified_by_deskr = false;
    }
    if let Some(ref mut cur) = journal.cursors {
        cur.modified_by_deskr = false;
    }
    if let Some(ref mut pers) = journal.personalization {
        pers.modified_by_deskr = false;
    }
    journal.clean_exit = false;
    journal.recovered_by_guard = false;
    let _ = journal_store.save(journal);
    ctx.layout_dirty = true;
    IpcResponse::Ack
}
