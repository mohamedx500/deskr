//! Live `IFolderView` refresh, off-screen/hidden icon suppression, and position seeding.
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};

use deskr_core::{
    FileObjectId, JournaledDesktopItem, MonitorDescriptor, WorkspaceState, normalize_path_key,
};
use deskr_features::unboxed_grid::{
    is_pos_visible_on_monitors, record_saved_position, stable_identity_key,
};
use deskr_features::unboxed_items::UnboxedDesktopEntry;
use deskr_platform::{DesktopFolders, DirectoryScanner, ScannedEntry};
use deskr_platform_windows::filesystem::WindowsFilesystem;

/// Scans user and public desktop folders for unboxed overlay reconciliation.
pub(crate) fn scan_desktop_entries(desktop_folders: Option<&DesktopFolders>) -> Vec<ScannedEntry> {
    let Some(f) = desktop_folders else {
        return Vec::new();
    };
    let mut out = WindowsFilesystem
        .scan_directory(&f.user_desktop, Default::default())
        .unwrap_or_default();
    if let Some(ref pub_dir) = f.public_desktop
        && let Ok(p) = WindowsFilesystem.scan_directory(pub_dir, Default::default())
    {
        out.extend(p);
    }
    out
}

/// Builds the set of pre-existing hidden/off-screen desktop identity keys and seeds `saved_positions`
/// with fresh live `IFolderView` coordinates so stale persisted positions never scramble the desktop.
pub(crate) fn reconcile_live_shell_activation(
    scanned: &[ScannedEntry],
    live_shell: &[JournaledDesktopItem],
    workspace: &WorkspaceState,
    monitors: &[MonitorDescriptor],
    saved_positions: &mut BTreeMap<String, (i32, i32)>,
) -> BTreeSet<String> {
    let mut suppressed = BTreeSet::new();
    if live_shell.is_empty() {
        return suppressed;
    }
    let (boxed_paths, boxed_fids) = collect_boxed_keys(workspace);
    let (vis_paths, vis_fids) =
        classify_live_shell_items(live_shell, monitors, saved_positions, &mut suppressed);
    for entry in scanned {
        let norm = normalize_path_key(&entry.path.to_string_lossy());
        let fid = FileObjectId::from_icon_source(&entry.source);
        let is_boxed =
            boxed_paths.contains(&norm) || fid.is_some_and(|id| boxed_fids.contains(&id));
        if is_boxed {
            continue;
        }
        let is_visible = vis_paths.contains(&norm) || fid.is_some_and(|id| vis_fids.contains(&id));
        if !is_visible {
            let ident = deskr_core::ShellItemIdentity::filesystem(
                fid,
                &entry.path.to_string_lossy(),
                entry.is_directory,
            );
            suppressed.insert(stable_identity_key(&ident));
            if !norm.is_empty() {
                suppressed.insert(format!("path:{norm}"));
            }
        }
    }
    suppressed
}

/// Removes entries that were off-screen or hidden in native Explorer prior to overlay activation.
pub(crate) fn retain_visible_unboxed_entries(
    entries: &mut Vec<UnboxedDesktopEntry>,
    suppressed: &BTreeSet<String>,
    monitors: &[MonitorDescriptor],
) {
    entries.retain(|entry| {
        if let Some(pos) = entry.original_pos_px
            && !is_pos_visible_on_monitors(pos, monitors)
        {
            return false;
        }
        let key = stable_identity_key(&entry.identity);
        if suppressed.contains(&key) {
            return false;
        }
        if !entry.identity.is_virtual() {
            let norm = normalize_path_key(entry.identity.resolvable_name());
            if !norm.is_empty() && suppressed.contains(&format!("path:{norm}")) {
                return false;
            }
        }
        true
    });
}

fn collect_boxed_keys(workspace: &WorkspaceState) -> (BTreeSet<String>, BTreeSet<FileObjectId>) {
    let mut paths = BTreeSet::new();
    let mut fids = BTreeSet::new();
    for item in workspace.items.values() {
        paths.insert(normalize_path_key(&item.path));
        if let Some(fid) = FileObjectId::from_icon_source(&item.source) {
            fids.insert(fid);
        }
    }
    (paths, fids)
}

fn classify_live_shell_items(
    live_shell: &[JournaledDesktopItem],
    monitors: &[MonitorDescriptor],
    saved_positions: &mut BTreeMap<String, (i32, i32)>,
    suppressed: &mut BTreeSet<String>,
) -> (BTreeSet<String>, BTreeSet<FileObjectId>) {
    let mut vis_paths = BTreeSet::new();
    let mut vis_fids = BTreeSet::new();
    for si in live_shell {
        let key = stable_identity_key(&si.identity);
        let norm = normalize_path_key(si.identity.resolvable_name());
        let visible = si
            .original_pos_px
            .is_none_or(|pos| is_pos_visible_on_monitors(pos, monitors));
        if visible {
            if let Some(pos) = si.original_pos_px {
                record_saved_position(saved_positions, &si.identity, pos);
            }
            if !norm.is_empty() {
                vis_paths.insert(norm);
            }
            if let Some(fid) = si.identity.primary_file_id() {
                vis_fids.insert(fid);
            }
        } else {
            suppressed.insert(key);
            if !norm.is_empty() {
                suppressed.insert(format!("path:{norm}"));
            }
        }
    }
    (vis_paths, vis_fids)
}
