//! Pure computation and click-through layout for unboxed desktop items (`ADR-0008`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use deskr_core::{
    DesktopDocument, FileObjectId, IconSourceKey, JournaledDesktopItem, RectI32,
    ShellItemIdentity, normalize_path_key,
};
use deskr_platform::ScannedEntry;

/// Resolved unboxed desktop item combining persistent [`ShellItemIdentity`] with native coordinates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnboxedDesktopEntry {
    /// Persistent type-specific identity (filesystem FileId/path, shortcut, or virtual CLSID).
    pub identity: ShellItemIdentity,
    /// Icon cache key matching `IconViewportCoordinator`.
    pub source: IconSourceKey,
    /// Filesystem path or virtual Shell parsing name (`::{CLSID}`) for icon extraction & launch.
    pub path: PathBuf,
    /// User-visible desktop label.
    pub display_name: String,
    /// Original virtual-screen pixel position from read-only `IFolderView`, if known.
    pub original_pos_px: Option<(i32, i32)>,
    /// Optional content stamp for cache invalidation (`(size_bytes, modified_epoch_secs)`).
    pub content_stamp: Option<(u64, u64)>,
}

struct BoxedExclusionSets<'a> {
    sources: BTreeSet<&'a IconSourceKey>,
    paths: BTreeSet<String>,
    file_ids: BTreeSet<FileObjectId>,
}

impl<'a> BoxedExclusionSets<'a> {
    fn from_doc(doc: &'a DesktopDocument) -> Self {
        let mut sources = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut file_ids = BTreeSet::new();
        for item in doc.state().items.values() {
            sources.insert(&item.source);
            paths.insert(normalize_path_key(&item.path));
            if let Some(fid) = FileObjectId::from_icon_source(&item.source) {
                file_ids.insert(fid);
            }
        }
        Self {
            sources,
            paths,
            file_ids,
        }
    }

    fn contains(&self, source: &IconSourceKey, norm_path: &str, fid: Option<FileObjectId>) -> bool {
        self.sources.contains(source)
            || self.paths.contains(norm_path)
            || fid.is_some_and(|id| self.file_ids.contains(&id))
    }
}

/// Computes unboxed desktop entries using persistent [`ShellItemIdentity`], merging filesystem
/// scans with read-only `IFolderView` items (including virtual items like Recycle Bin / This PC).
#[must_use]
pub fn compute_unboxed_entries(
    desktop_entries: &[ScannedEntry],
    shell_items: &[JournaledDesktopItem],
    doc: &DesktopDocument,
) -> Vec<UnboxedDesktopEntry> {
    let boxed = BoxedExclusionSets::from_doc(doc);
    let (shell_by_path, shell_by_fid) = index_non_virtual_shell_items(shell_items);
    let mut out = collect_virtual_shell_entries(shell_items);
    collect_filesystem_unboxed_entries(
        desktop_entries,
        &boxed,
        &shell_by_path,
        &shell_by_fid,
        &mut out,
    );
    out.sort_by(|a, b| {
        b.identity
            .is_virtual()
            .cmp(&a.identity.is_virtual())
            .then_with(|| {
                a.display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase())
            })
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

fn index_non_virtual_shell_items(
    shell_items: &[JournaledDesktopItem],
) -> (
    BTreeMap<String, &JournaledDesktopItem>,
    BTreeMap<FileObjectId, &JournaledDesktopItem>,
) {
    let mut by_path = BTreeMap::new();
    let mut by_fid = BTreeMap::new();
    for si in shell_items {
        if !si.identity.is_virtual() {
            by_path.insert(normalize_path_key(si.identity.resolvable_name()), si);
            if let Some(fid) = si.identity.primary_file_id() {
                by_fid.insert(fid, si);
            }
        }
    }
    (by_path, by_fid)
}

fn collect_virtual_shell_entries(
    shell_items: &[JournaledDesktopItem],
) -> Vec<UnboxedDesktopEntry> {
    let mut seen_virtual = BTreeSet::new();
    let mut out = Vec::new();
    for si in shell_items {
        if let ShellItemIdentity::VirtualShell {
            parsing_name,
            clsid,
        } = &si.identity
        {
            let key = clsid
                .clone()
                .unwrap_or_else(|| parsing_name.to_ascii_uppercase());
            if seen_virtual.insert(key) {
                out.push(UnboxedDesktopEntry {
                    identity: si.identity.clone(),
                    source: IconSourceKey::Path(parsing_name.clone()),
                    path: PathBuf::from(parsing_name),
                    display_name: si.display_name.clone(),
                    original_pos_px: si.original_pos_px,
                    content_stamp: None,
                });
            }
        }
    }
    out
}

fn collect_filesystem_unboxed_entries(
    desktop_entries: &[ScannedEntry],
    boxed: &BoxedExclusionSets<'_>,
    shell_by_path: &BTreeMap<String, &JournaledDesktopItem>,
    shell_by_fid: &BTreeMap<FileObjectId, &JournaledDesktopItem>,
    out: &mut Vec<UnboxedDesktopEntry>,
) {
    let mut seen_paths = BTreeSet::new();
    let mut seen_fids = BTreeSet::new();
    for entry in desktop_entries {
        let norm = normalize_path_key(&entry.path.to_string_lossy());
        let fid = FileObjectId::from_icon_source(&entry.source);
        if boxed.contains(&entry.source, &norm, fid) || !seen_paths.insert(norm.clone()) {
            continue;
        }
        if let Some(id) = fid
            && !seen_fids.insert(id)
        {
            continue;
        }
        let matched = fid
            .and_then(|id| shell_by_fid.get(&id).copied())
            .or_else(|| shell_by_path.get(&norm).copied());
        let identity = matched.map_or_else(
            || {
                ShellItemIdentity::filesystem(
                    fid,
                    &entry.path.to_string_lossy(),
                    entry.is_directory,
                )
            },
            |m| m.identity.clone(),
        );
        let display_name = matched
            .map(|m| m.display_name.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| entry.file_name.clone());
        out.push(UnboxedDesktopEntry {
            identity,
            source: entry.source.clone(),
            path: entry.path.clone(),
            display_name,
            original_pos_px: matched.and_then(|m| m.original_pos_px),
            content_stamp: Some((
                entry.metadata.size_bytes,
                entry.metadata.modified_epoch_secs,
            )),
        });
    }
}

/// Computes `unboxed_items = desktop_entries \ boxed_items` deterministically.
#[must_use]
pub fn compute_unboxed_items(
    desktop_entries: &[ScannedEntry],
    doc: &DesktopDocument,
) -> Vec<ScannedEntry> {
    let boxed = BoxedExclusionSets::from_doc(doc);
    let mut seen_paths = BTreeSet::new();
    let mut out = Vec::new();
    for entry in desktop_entries {
        let norm = normalize_path_key(&entry.path.to_string_lossy());
        let fid = FileObjectId::from_icon_source(&entry.source);
        if boxed.contains(&entry.source, &norm, fid) {
            continue;
        }
        if seen_paths.insert(norm) {
            out.push(entry.clone());
        }
    }
    out.sort_by(|a, b| {
        a.file_name
            .to_ascii_lowercase()
            .cmp(&b.file_name.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

/// Places unboxed entries honoring captured native `IFolderView` coordinates snapped onto
/// a clean non-overlapping DPI-scaled desktop grid inside `work_area_px`.
#[must_use]
pub fn layout_unboxed_entries(
    entries: &[UnboxedDesktopEntry],
    work_area_px: RectI32,
    dpi: u32,
) -> Vec<(usize, RectI32)> {
    crate::unboxed_grid::layout_unboxed_entries_with_saved(
        entries,
        &BTreeMap::new(),
        work_area_px,
        dpi,
    )
}

/// Computes column-major desktop-icon tile rects in monitor-local pixels for `WM_NCHITTEST` hit-testing.
#[must_use]
pub fn layout_unboxed_grid(
    items: &[ScannedEntry],
    work_area_px: RectI32,
    dpi: u32,
) -> Vec<(usize, RectI32)> {
    if items.is_empty() || work_area_px.width <= 0 || work_area_px.height <= 0 {
        return Vec::new();
    }
    let grid = crate::unboxed_grid::DesktopGridSpec::for_work_area(work_area_px, dpi);
    let max_slots = grid.rows_per_col.saturating_mul(grid.max_cols);
    (0..items.len().min(max_slots))
        .map(|idx| {
            let col = idx / grid.rows_per_col;
            let row = idx % grid.rows_per_col;
            (idx, grid.cell_rect(col, row))
        })
        .collect()
}

#[cfg(test)]
pub(crate) const fn rects_overlap(a: RectI32, b: RectI32) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

#[cfg(test)]
#[path = "unboxed_items_tests.rs"]
mod tests;
