//! Quick `+` tab creation, inline tab rename, and auto-rollup hold-open helpers for desktop boxes.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::time::Instant;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, TabId,
    TabSource, WorkspaceState, dip_to_px, normalize_path_key,
};
use deskr_features::box_anim::AUTO_ROLLUP_FAR_MARGIN_DIP;
use deskr_features::box_interaction::BoxInteractionState;
use deskr_platform::DesktopFolders;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;

use crate::host_dnd::HostDndCoordinator;
use crate::host_input::HostInputContext;
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;
use crate::host_unboxed_drag::resolve_box_at_screen_px;

/// Returns `true` ONLY when at least one Box tab contains a desktop-backed item requiring deduplication.
///
/// Strictly returns `false` for empty boxes and for Folder Portal / Manual boxes containing only
/// non-Desktop paths, guaranteeing zero unsolicited desktop hiding or icon mutations.
pub(crate) fn workspace_has_desktop_items(
    workspace: &WorkspaceState,
    desktop_folders: Option<&DesktopFolders>,
) -> bool {
    let any_item = !workspace.boxes.is_empty()
        && workspace
            .boxes
            .iter()
            .any(|b| b.tabs.iter().any(|t| !t.item_ids.is_empty()));
    if !any_item {
        return false;
    }
    let Some(folders) = desktop_folders else {
        return true;
    };
    let user_prefix = normalize_dir_prefix(&folders.user_desktop);
    let pub_prefix = folders.public_desktop.as_deref().map(normalize_dir_prefix);
    workspace
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .flat_map(|t| t.item_ids.iter())
        .filter_map(|id| workspace.items.get(id))
        .any(|it| {
            let norm = normalize_path_key(&it.path);
            (!user_prefix.is_empty() && norm.starts_with(&user_prefix))
                || pub_prefix
                    .as_deref()
                    .is_some_and(|p| !p.is_empty() && norm.starts_with(p))
        })
}

/// Migrates legacy `(!hide && !unboxed)` configs when a desktop item is explicitly dropped into a Box.
/// Never overrides an explicit user preference (`hide_desktop_icons == false` with `unboxed == true`).
pub(crate) fn ensure_dedup_on_desktop_drop(
    doc: &DesktopDocument,
    config: &mut Config,
    desktop_folders: Option<&DesktopFolders>,
    safe_mode: bool,
) -> bool {
    if safe_mode
        || crate::host_adapter::is_headless_test_desktop()
        || config.general.hide_desktop_icons
        || config.general.unboxed_icons_stay_visible
    {
        return false;
    }
    if workspace_has_desktop_items(doc.state(), desktop_folders) {
        config.general.hide_desktop_icons = true;
        config.general.unboxed_icons_stay_visible = true;
        return true;
    }
    false
}

fn normalize_dir_prefix(dir: &std::path::Path) -> String {
    let mut s = normalize_path_key(&dir.to_string_lossy());
    if !s.is_empty() && !s.ends_with('/') {
        s.push('/');
    }
    s
}

/// Returns `true` when the OS cursor is already clearly past `AUTO_ROLLUP_FAR_MARGIN_DIP` outside `box_id`.
pub(crate) fn is_cursor_far_from_box(manager: &WindowsDesktopManager, box_id: BoxId) -> bool {
    let Some(win) = manager.get(box_id) else {
        return false;
    };
    let dpi = win.current_dpi().max(96);
    let margin_px = dip_to_px(AUTO_ROLLUP_FAR_MARGIN_DIP, dpi);
    win.cursor_distance_outside_px()
        .is_some_and(|dist| dist > margin_px)
}

/// Expedites any pending auto-rollup grace timer immediately once the cursor moves clearly away.
/// Zero overhead when idle: returns immediately if no box has a pending rollup deadline.
pub(crate) fn reconcile_pending_auto_rollups(
    st: &mut HostRenderState,
    manager: &WindowsDesktopManager,
    doc: &DesktopDocument,
    now: Instant,
) {
    if !st.anim.has_pending_rollup_deadline() {
        return;
    }
    for dbox in &doc.state().boxes {
        if st.anim.has_pending_rollup_for(dbox.id)
            && is_cursor_far_from_box(manager, dbox.id)
            && st.anim.expedite_rollup_now(dbox.id, now)
        {
            st.dirty_boxes.insert(dbox.id);
        }
    }
}

/// Reconciles per-box auto-rollup hold-open state each frame before stepping animations.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_all_box_hold_open(
    st: &mut HostRenderState,
    doc: &DesktopDocument,
    placements: &BTreeMap<BoxId, BoxPlacement>,
    monitors: &[MonitorDescriptor],
    boxes_visible: bool,
    dnd: &HostDndCoordinator,
    unboxed: &HostUnboxedState,
    now: Instant,
    motion: &MotionConfig,
) {
    let ole_hover = dnd.shared.borrow().active_hover_box;
    let unboxed_hover = unboxed
        .dragged_screen_px()
        .and_then(|pt| resolve_box_at_screen_px(pt, doc, placements, monitors, boxes_visible));
    let item_drag_pair = st
        .active_item_drag
        .as_ref()
        .map(|d| (d.source_box, d.hovered_box));
    let os_reduce = st.visual_prefs.reduce_animations;
    for dbox in &doc.state().boxes {
        let hold = st.menu_open_box == Some(dbox.id)
            || ole_hover == Some(dbox.id)
            || unboxed_hover == Some(dbox.id)
            || item_drag_pair.is_some_and(|(s, h)| s == dbox.id || h == Some(dbox.id))
            || st
                .interactions
                .get(&dbox.id)
                .is_some_and(BoxInteractionState::holds_open);
        if st
            .anim
            .sync_hold_open(dbox.id, hold, now, motion, os_reduce)
        {
            st.dirty_boxes.insert(dbox.id);
        }
    }
}

/// Creates a uniquely named manual tab (`Tab 2`, `Tab 3`, ...), switches to it, and starts inline rename.
pub(crate) fn quick_add_tab(box_id: BoxId, hctx: &mut HostInputContext<'_>) {
    commit_pending_tab_rename(box_id, hctx);
    let Some(name) = next_unique_tab_name(box_id, hctx) else {
        return;
    };
    let Ok(new_tab_id) = hctx.doc.add_tab(box_id, &name, TabSource::Manual) else {
        return;
    };
    let _ = hctx.doc.set_active_tab(box_id, new_tab_id);
    hctx.render.anim.on_tab_switched(
        box_id,
        hctx.motion,
        hctx.render.visual_prefs.reduce_animations,
    );
    hctx.render
        .interactions
        .entry(box_id)
        .or_default()
        .begin_tab_rename(new_tab_id, &name, true);
    hctx.persistence.mark_dirty(hctx.now_mono);
    hctx.render.workspace_changed = true;
    hctx.render.mark_box_dirty(box_id);
}

fn next_unique_tab_name(box_id: BoxId, hctx: &HostInputContext<'_>) -> Option<String> {
    let dbox = hctx.doc.state().boxes.iter().find(|b| b.id == box_id)?;
    let prefix = hctx.render.catalog.box_ui.new_tab_prefix.trim();
    let base = if prefix.is_empty() { "Tab" } else { prefix };
    let mut n = dbox.tabs.len() + 1;
    loop {
        let candidate = format!("{base} {n}");
        if !dbox
            .tabs
            .iter()
            .any(|t| t.name.eq_ignore_ascii_case(&candidate))
        {
            return Some(candidate);
        }
        n += 1;
    }
}

/// Begins inline editing on an existing tab pill inside `box_id`.
pub(crate) fn begin_tab_rename(box_id: BoxId, tab_id: TabId, hctx: &mut HostInputContext<'_>) {
    let Some(name) = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == tab_id))
        .map(|t| t.name.clone())
    else {
        return;
    };
    hctx.render
        .interactions
        .entry(box_id)
        .or_default()
        .begin_tab_rename(tab_id, &name, true);
    hctx.render.mark_box_dirty(box_id);
}

/// Commits an inline tab rename to `DesktopDocument` and broadcasts sync to Control Center.
pub(crate) fn commit_tab_rename(
    box_id: BoxId,
    tab_id: TabId,
    new_name: String,
    hctx: &mut HostInputContext<'_>,
) {
    let changed = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == tab_id))
        .is_some_and(|t| t.name != new_name.trim());
    if changed && hctx.doc.rename_tab(tab_id, &new_name).is_ok() {
        hctx.persistence.mark_dirty(hctx.now_mono);
        hctx.render.workspace_changed = true;
    }
    hctx.render.mark_box_dirty(box_id);
}

/// Flushes any active inline tab rename before focus loss or pointer switch.
pub(crate) fn commit_pending_tab_rename(box_id: BoxId, hctx: &mut HostInputContext<'_>) {
    let pending = hctx
        .render
        .interactions
        .get_mut(&box_id)
        .and_then(deskr_features::box_interaction::BoxInteractionState::finish_tab_rename);
    if let Some((tab_id, new_name)) = pending {
        commit_tab_rename(box_id, tab_id, new_name, hctx);
    }
}

/// Returns `true` when `box_id` is actively held open (rename, filter, menu, drag-over, move/resize).
pub(crate) fn box_holds_open(box_id: BoxId, hctx: &HostInputContext<'_>) -> bool {
    if hctx.render.menu_open_box == Some(box_id) {
        return true;
    }
    if hctx
        .render
        .interactions
        .get(&box_id)
        .is_some_and(deskr_features::box_interaction::BoxInteractionState::holds_open)
    {
        return true;
    }
    if hctx.dnd.shared.borrow().active_hover_box == Some(box_id) {
        return true;
    }
    if hctx
        .render
        .active_item_drag
        .as_ref()
        .is_some_and(|d| d.source_box == box_id || d.hovered_box == Some(box_id))
    {
        return true;
    }
    if let Some(pt) = hctx.unboxed.dragged_screen_px()
        && resolve_box_at_screen_px(
            pt,
            hctx.doc,
            hctx.cached_placements,
            hctx.monitors,
            *hctx.boxes_visible,
        ) == Some(box_id)
    {
        return true;
    }
    false
}
