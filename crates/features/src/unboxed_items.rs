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

/// Places unboxed entries honoring captured native `IFolderView` coordinates when valid and
/// collision-free inside `work_area_px`, falling back to column-major grid slots otherwise.
#[must_use]
pub fn layout_unboxed_entries(
    entries: &[UnboxedDesktopEntry],
    work_area_px: RectI32,
    dpi: u32,
) -> Vec<(usize, RectI32)> {
    if entries.is_empty() || work_area_px.width <= 0 || work_area_px.height <= 0 {
        return Vec::new();
    }
    let metrics = GridMetrics::for_work_area(work_area_px, dpi);
    let mut placed: Vec<(usize, RectI32)> = Vec::with_capacity(entries.len());
    let mut deferred = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        if let Some(cand) = native_tile_rect(entry.original_pos_px, work_area_px, metrics)
            && !placed.iter().any(|(_, r)| rects_overlap(*r, cand))
        {
            placed.push((idx, cand));
        } else {
            deferred.push(idx);
        }
    }
    place_deferred_in_grid(&deferred, metrics, &mut placed);
    placed.sort_by_key(|(idx, _)| *idx);
    placed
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
    let m = GridMetrics::for_work_area(work_area_px, dpi);
    let max_slots = m.rows_per_col.saturating_mul(m.max_cols);
    (0..items.len().min(max_slots))
        .map(|idx| (idx, m.slot_rect(idx)))
        .collect()
}

#[derive(Clone, Copy)]
struct GridMetrics {
    margin: i32,
    cell_w: i32,
    cell_h: i32,
    gap: i32,
    rows_per_col: usize,
    max_cols: usize,
}

impl GridMetrics {
    fn for_work_area(work_area_px: RectI32, dpi: u32) -> Self {
        let scale = dpi.max(96) as i32;
        let scale_px = |dip: i32| ((dip * scale) + 48) / 96;
        let margin = scale_px(12);
        let cell_w = scale_px(84).max(32);
        let cell_h = scale_px(92).max(32);
        let gap = scale_px(8);
        let usable_h = (work_area_px.height - margin * 2).max(cell_h);
        let rows_per_col = ((usable_h + gap) / (cell_h + gap)).max(1) as usize;
        let max_cols = (((work_area_px.width - margin * 2).max(cell_w) + gap) / (cell_w + gap))
            .max(1) as usize;
        Self {
            margin,
            cell_w,
            cell_h,
            gap,
            rows_per_col,
            max_cols,
        }
    }

    fn slot_rect(self, slot_idx: usize) -> RectI32 {
        let col = slot_idx / self.rows_per_col;
        let row = slot_idx % self.rows_per_col;
        RectI32::new(
            self.margin + (col as i32) * (self.cell_w + self.gap),
            self.margin + (row as i32) * (self.cell_h + self.gap),
            self.cell_w,
            self.cell_h,
        )
    }
}

fn native_tile_rect(
    original_pos_px: Option<(i32, i32)>,
    work_area_px: RectI32,
    m: GridMetrics,
) -> Option<RectI32> {
    let (sx, sy) = original_pos_px?;
    let lx = sx - work_area_px.x;
    let ly = sy - work_area_px.y;
    let inside = lx >= 0
        && ly >= 0
        && lx + m.cell_w <= work_area_px.width
        && ly + m.cell_h <= work_area_px.height;
    inside.then_some(RectI32::new(lx, ly, m.cell_w, m.cell_h))
}

fn place_deferred_in_grid(
    deferred: &[usize],
    m: GridMetrics,
    placed: &mut Vec<(usize, RectI32)>,
) {
    let max_slots = m.rows_per_col.saturating_mul(m.max_cols);
    let mut slot_idx = 0usize;
    for &idx in deferred {
        while slot_idx < max_slots {
            let cand = m.slot_rect(slot_idx);
            slot_idx += 1;
            if !placed.iter().any(|(_, r)| rects_overlap(*r, cand)) {
                placed.push((idx, cand));
                break;
            }
        }
    }
}

const fn rects_overlap(a: RectI32, b: RectI32) -> bool {
    a.x < b.x + b.width && a.x + a.width > b.x && a.y < b.y + b.height && a.y + a.height > b.y
}

#[cfg(test)]
#[path = "unboxed_items_tests.rs"]
mod tests;
