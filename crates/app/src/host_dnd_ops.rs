//! Document and portal filesystem mutation handlers for completed OLE drop operations.
#![cfg(windows)]

use std::path::PathBuf;

use deskr_core::{BoxId, DesktopDocument, DesktopTab, SortMode, TabId, TabSource};
use deskr_platform::{
    DirectoryScanner, DropEffect, DropTargetHit, IconProvider, ShellExecutor, ShellFileOps,
};
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::shell_ops::WindowsShellOps;

use crate::host_dnd::ActiveInternalDrag;

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_drop_op(
    doc: &mut DesktopDocument,
    box_id: BoxId,
    hit: DropTargetHit,
    paths: &[PathBuf],
    effect: DropEffect,
    internal: Option<&ActiveInternalDrag>,
    now_epoch_secs: u64,
) -> bool {
    match hit {
        DropTargetHit::ExecutableTile { target_path, .. } => {
            let _ = WindowsShellOps.open_with(&target_path, paths);
            false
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
                apply_portal_drop(doc, tab_id, paths, effect)
            }
        }
        DropTargetHit::None => false,
    }
}

fn find_tab_in_doc(doc: &DesktopDocument, tab_id: TabId) -> Option<&DesktopTab> {
    doc.state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .find(|t| t.id == tab_id)
}

fn try_apply_internal_drag(
    doc: &mut DesktopDocument,
    tab_id: TabId,
    insert_index: Option<usize>,
    drag: &ActiveInternalDrag,
) -> Option<bool> {
    if drag.source_tab == tab_id {
        return Some(
            insert_index
                .is_some_and(|idx| doc.reorder_tab_items(tab_id, &drag.item_ids, idx).is_ok()),
        );
    }
    if find_tab_in_doc(doc, drag.source_tab).is_some_and(|t| matches!(t.source, TabSource::Manual))
    {
        let mut moved = false;
        for &id in &drag.item_ids {
            if doc.move_item(id, drag.source_tab, tab_id).is_ok() {
                moved = true;
            }
        }
        return Some(moved);
    }
    None
}

fn apply_manual_drop(
    doc: &mut DesktopDocument,
    _box_id: BoxId,
    tab_id: TabId,
    insert_index: Option<usize>,
    paths: &[PathBuf],
    internal: Option<&ActiveInternalDrag>,
    now_epoch_secs: u64,
) -> bool {
    if let Some(drag) = internal
        && let Some(done) = try_apply_internal_drag(doc, tab_id, insert_index, drag)
    {
        return done;
    }
    let Some(tab) = find_tab_in_doc(doc, tab_id) else {
        return false;
    };
    if !matches!(tab.source, TabSource::Manual) {
        return false;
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
    !added_ids.is_empty()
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
