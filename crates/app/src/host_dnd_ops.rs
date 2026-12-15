//! Document and portal filesystem mutation handlers for completed OLE drop operations.
#![cfg(windows)]

use std::path::PathBuf;

use deskr_core::{
    BoxId, DesktopDocument, DesktopTab, ItemId, MonitorDescriptor, SortMode, TabId, TabSource,
};
use deskr_platform::{
    DesktopFolders, DirectoryScanner, DropEffect, DropTargetHit, IconProvider, ShellExecutor,
    ShellFileOps,
};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::shell_ops::WindowsShellOps;

use crate::host_dnd::{ActiveInternalDrag, HostDndCoordinator, PendingDndOp};
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;

/// Summary returned after draining all queued OLE drag-and-drop operations.
#[derive(Debug, Default)]
pub(crate) struct DndDrainSummary {
    pub(crate) doc_changed: bool,
    pub(crate) positions_changed: bool,
    pub(crate) dirty_boxes: Vec<BoxId>,
}

/// Drains and applies all queued OLE drag-and-drop operations across Boxes and Desktop surfaces.
#[allow(clippy::too_many_arguments)]
pub(crate) fn drain_and_apply_dnd_ops(
    dnd: &HostDndCoordinator,
    doc: &mut DesktopDocument,
    render: &mut HostRenderState,
    unboxed: &mut HostUnboxedState,
    manager: &WindowsDesktopManager,
    monitors: &[MonitorDescriptor],
    desktop_folders: Option<&DesktopFolders>,
    now_epoch_secs: u64,
) -> DndDrainSummary {
    let mut summary = DndDrainSummary::default();
    for op in dnd.take_pending_ops() {
        apply_single_pending_op(
            op,
            doc,
            render,
            unboxed,
            manager,
            monitors,
            desktop_folders,
            now_epoch_secs,
            &mut summary,
        );
    }
    summary
}

#[allow(clippy::too_many_arguments)]
fn apply_single_pending_op(
    op: PendingDndOp,
    doc: &mut DesktopDocument,
    render: &mut HostRenderState,
    unboxed: &mut HostUnboxedState,
    manager: &WindowsDesktopManager,
    monitors: &[MonitorDescriptor],
    desktop_folders: Option<&DesktopFolders>,
    now_epoch_secs: u64,
    summary: &mut DndDrainSummary,
) {
    match op {
        PendingDndOp::HoverTab { box_id, tab_id } => {
            if doc.set_active_tab(box_id, tab_id).is_ok() {
                summary.doc_changed = true;
                push_unique_box(&mut summary.dirty_boxes, box_id);
            }
        }
        PendingDndOp::DropOnBox {
            box_id,
            hit,
            paths,
            effect,
            internal,
        } => {
            let out = apply_drop_op(
                doc,
                box_id,
                hit,
                &paths,
                effect,
                internal.as_ref(),
                now_epoch_secs,
            );
            apply_box_drop_selection_cleanup(box_id, out, render, unboxed, summary);
        }
        PendingDndOp::DropOnDesktop {
            drop_screen_px,
            paths,
            effect,
            internal,
        } => {
            let out = crate::host_dnd::desktop::apply_desktop_drop_op(
                doc,
                render,
                unboxed,
                manager,
                monitors,
                desktop_folders,
                drop_screen_px,
                &paths,
                effect,
                internal,
            );
            record_desktop_drop_outcome(out, unboxed, summary);
        }
    }
}

fn record_desktop_drop_outcome(
    out: crate::host_dnd::desktop::DesktopDropOutcome,
    unboxed: &mut HostUnboxedState,
    summary: &mut DndDrainSummary,
) {
    summary.doc_changed |= out.doc_changed;
    summary.positions_changed |= out.positions_changed;
    if let Some(src_box) = out.source_box {
        push_unique_box(&mut summary.dirty_boxes, src_box);
    }
    if !out.native_targets.is_empty() {
        unboxed.queue_native_positions(out.native_targets);
    }
}

fn push_unique_box(boxes: &mut Vec<BoxId>, id: BoxId) {
    if !boxes.contains(&id) {
        boxes.push(id);
    }
}

fn apply_box_drop_selection_cleanup(
    target_box: BoxId,
    out: BoxDropOutcome,
    render: &mut HostRenderState,
    unboxed: &mut HostUnboxedState,
    summary: &mut DndDrainSummary,
) {
    if let Some((src_box, ids)) = out.clear_source_box_selection {
        let inter = render.interactions.entry(src_box).or_default();
        for id in ids {
            inter.selected.remove(&id);
        }
        push_unique_box(&mut summary.dirty_boxes, src_box);
    }
    if !out.clear_unboxed_keys.is_empty() {
        unboxed.remove_selected_keys(&out.clear_unboxed_keys);
    }
    if out.doc_changed {
        summary.doc_changed = true;
        push_unique_box(&mut summary.dirty_boxes, target_box);
    }
}

/// Outcome of applying a [`crate::host_dnd::PendingDndOp::DropOnBox`] operation.
#[derive(Debug, Default)]
pub(crate) struct BoxDropOutcome {
    pub(crate) doc_changed: bool,
    pub(crate) clear_source_box_selection: Option<(BoxId, Vec<ItemId>)>,
    pub(crate) clear_unboxed_keys: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_drop_op(
    doc: &mut DesktopDocument,
    box_id: BoxId,
    hit: DropTargetHit,
    paths: &[PathBuf],
    effect: DropEffect,
    internal: Option<&ActiveInternalDrag>,
    now_epoch_secs: u64,
) -> BoxDropOutcome {
    match hit {
        DropTargetHit::ExecutableTile { target_path, .. } => {
            let _ = WindowsShellOps.open_with(&target_path, paths);
            BoxDropOutcome::default()
        }
        DropTargetHit::BoxInsertion {
            tab_id,
            insert_index,
            is_virtual_box,
            ..
        } => {
            if is_virtual_box {
                apply_manual_drop(
                    doc,
                    box_id,
                    tab_id,
                    insert_index,
                    paths,
                    internal,
                    now_epoch_secs,
                )
            } else {
                BoxDropOutcome {
                    doc_changed: apply_portal_drop(doc, tab_id, paths, effect),
                    ..Default::default()
                }
            }
        }
        DropTargetHit::None => BoxDropOutcome::default(),
    }
}

fn find_tab_in_doc(doc: &DesktopDocument, tab_id: TabId) -> Option<&DesktopTab> {
    doc.state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .find(|t| t.id == tab_id)
}

fn try_apply_internal_box_drag(
    doc: &mut DesktopDocument,
    target_box: BoxId,
    tab_id: TabId,
    insert_index: Option<usize>,
    drag: &ActiveInternalDrag,
) -> Option<BoxDropOutcome> {
    let ActiveInternalDrag::BoxItems {
        source_box,
        source_tab,
        item_ids,
        ..
    } = drag
    else {
        return None;
    };
    if *source_tab == tab_id {
        let target_idx = insert_index
            .unwrap_or_else(|| find_tab_in_doc(doc, tab_id).map_or(0, |t| t.item_ids.len()));
        let changed = doc.reorder_tab_items(tab_id, item_ids, target_idx).is_ok();
        return Some(BoxDropOutcome {
            doc_changed: changed,
            ..Default::default()
        });
    }
    if find_tab_in_doc(doc, *source_tab).is_some_and(|t| matches!(t.source, TabSource::Manual))
        && find_tab_in_doc(doc, tab_id).is_some_and(|t| matches!(t.source, TabSource::Manual))
    {
        let mut moved = false;
        for &id in item_ids {
            if doc.move_item(id, *source_tab, tab_id).is_ok() {
                moved = true;
            }
        }
        if moved && let Some(idx) = insert_index {
            let _ = doc.reorder_tab_items(tab_id, item_ids, idx);
        }
        if moved && *source_box != target_box {
            let _ = doc.set_active_tab(target_box, tab_id);
        }
        return Some(BoxDropOutcome {
            doc_changed: moved,
            clear_source_box_selection: moved.then(|| (*source_box, item_ids.clone())),
            ..Default::default()
        });
    }
    None
}

fn apply_manual_drop(
    doc: &mut DesktopDocument,
    box_id: BoxId,
    tab_id: TabId,
    insert_index: Option<usize>,
    paths: &[PathBuf],
    internal: Option<&ActiveInternalDrag>,
    now_epoch_secs: u64,
) -> BoxDropOutcome {
    if let Some(drag) = internal
        && let Some(done) = try_apply_internal_box_drag(doc, box_id, tab_id, insert_index, drag)
    {
        return done;
    }
    let Some(tab) = find_tab_in_doc(doc, tab_id) else {
        return BoxDropOutcome::default();
    };
    if !matches!(tab.source, TabSource::Manual) {
        return BoxDropOutcome::default();
    }
    let is_manual_none = tab.sort.mode == SortMode::None;
    let manual_opts = deskr_platform::ScanOptions {
        recursive: false,
        include_hidden: true,
        include_system: true,
    };
    let mut added_ids = Vec::new();
    for path in paths {
        if let Ok(Some(entry)) = WindowsFilesystem.inspect_entry(path, manual_opts) {
            let mut obs = entry.to_observation();
            if let Ok(src) = WindowsIconProvider.resolve_source_key(path) {
                obs.source = src;
            }
            if let Ok(id) = doc.add_item(tab_id, obs, now_epoch_secs) {
                added_ids.push(id);
            }
        }
    }
    if is_manual_none
        && let Some(idx) = insert_index
        && !added_ids.is_empty()
    {
        let _ = doc.reorder_tab_items(tab_id, &added_ids, idx);
    }
    let clear_unboxed_keys = if added_ids.is_empty() {
        Vec::new()
    } else {
        unboxed_keys_from_drag(internal)
    };
    BoxDropOutcome {
        doc_changed: !added_ids.is_empty(),
        clear_source_box_selection: None,
        clear_unboxed_keys,
    }
}

fn unboxed_keys_from_drag(internal: Option<&ActiveInternalDrag>) -> Vec<String> {
    let Some(ActiveInternalDrag::UnboxedItems { items, .. }) = internal else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|i| !i.identity.is_virtual())
        .map(|i| deskr_features::unboxed_grid::stable_identity_key(&i.identity))
        .collect()
}

fn apply_portal_drop(
    doc: &DesktopDocument,
    tab_id: TabId,
    paths: &[PathBuf],
    effect: DropEffect,
) -> bool {
    let Some(TabSource::FolderPortal { root_path, .. }) =
        find_tab_in_doc(doc, tab_id).map(|t| &t.source)
    else {
        return false;
    };
    let dest = PathBuf::from(root_path);
    match effect {
        DropEffect::Copy => WindowsShellOps.copy_items(paths, &dest).is_ok(),
        DropEffect::Move => WindowsShellOps.move_items(paths, &dest).is_ok(),
        DropEffect::Link => WindowsShellOps.create_links(paths, &dest).is_ok(),
        DropEffect::None => false,
    }
}
