//! Drop-target execution and floating drag-ghost construction for `UnboxedDesktopOverlay`.
#![cfg(windows)]

use std::collections::BTreeMap;

use deskr_core::{
    BoxId, DesktopDocument, ItemKind, ItemMetadata, ItemObservation, RectI32, TabSource,
};
use deskr_features::unboxed_grid::{DesktopGridSpec, record_saved_position, stable_identity_key};
use deskr_features::unboxed_items::UnboxedDesktopEntry;
use deskr_platform::{DirectoryScanner, IconProvider, ScanOptions};
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_ui_kit::{BitmapId, Rect, UnboxedDragGhost};

use super::{
    DraggedUnboxedItem, ExternalBoxDragPreview, UnboxedDragState, preview_multi_drop_cells,
};

/// Repositions all `items` to `drop_screen_px` preserving relative grid offsets without shifting unselected icons.
#[allow(clippy::too_many_arguments)]
pub(crate) fn reposition_unboxed_entries_at_drop(
    items: &[DraggedUnboxedItem],
    tile_rects_px: &mut [RectI32],
    tile_rects_dip: &mut [Rect],
    saved_positions: &mut BTreeMap<String, (i32, i32)>,
    drop_screen_px: (i32, i32),
    grid: &DesktopGridSpec,
) -> bool {
    let placed = preview_multi_drop_cells(drop_screen_px, items, tile_rects_px, grid);
    if placed.is_empty() {
        return false;
    }
    for (item, (_entry_idx, (col, row), rect_px, rect_dip)) in items.iter().zip(placed) {
        if let Some(slot) = tile_rects_px.get_mut(item.entry_idx) {
            *slot = rect_px;
        }
        if let Some(slot) = tile_rects_dip.get_mut(item.entry_idx) {
            *slot = rect_dip;
        }
        record_saved_position(
            saved_positions,
            &item.identity,
            grid.cell_screen_origin(col, row),
        );
    }
    true
}

/// Moves ALL non-virtual dragged desktop items into `target_box`'s active manual tab in one batch.
pub(crate) fn add_unboxed_entries_to_box(
    items: &[DraggedUnboxedItem],
    entries: &[UnboxedDesktopEntry],
    target_box: BoxId,
    doc: &mut DesktopDocument,
    now_epoch_secs: u64,
) -> Vec<String> {
    let Some(tab_id) = doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == target_box)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .filter(|t| matches!(t.source, TabSource::Manual))
        .map(|t| t.id)
    else {
        return Vec::new();
    };
    let opts = ScanOptions {
        recursive: false,
        include_hidden: true,
        include_system: true,
    };
    let mut moved_keys = Vec::new();
    for item in items {
        let Some(entry) = entries.get(item.entry_idx) else {
            continue;
        };
        if !entry.identity.is_virtual()
            && doc
                .add_item(tab_id, build_box_observation(entry, opts), now_epoch_secs)
                .is_ok()
        {
            moved_keys.push(stable_identity_key(&entry.identity));
        }
    }
    moved_keys
}

fn build_box_observation(entry: &UnboxedDesktopEntry, opts: ScanOptions) -> ItemObservation {
    match WindowsFilesystem.inspect_entry(&entry.path, opts) {
        Ok(Some(scanned)) => {
            let mut o = scanned.to_observation();
            if let Ok(src) = WindowsIconProvider.resolve_source_key(&entry.path) {
                o.source = src;
            }
            o
        }
        _ => ItemObservation {
            source: entry.source.clone(),
            path: entry.path.to_string_lossy().into_owned(),
            display_name: entry.display_name.clone(),
            kind: if entry.path.is_dir() {
                ItemKind::Directory
            } else {
                ItemKind::File
            },
            metadata: ItemMetadata::default(),
        },
    }
}

/// Builds the active `UnboxedDragGhost` from either an internal desktop multi-drag or Box drag-out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_active_drag_ghost<'a>(
    drag: Option<&'a UnboxedDragState>,
    external: Option<&'a ExternalBoxDragPreview>,
    entries: &'a [UnboxedDesktopEntry],
    tile_rects_dip: &[Rect],
    bitmaps: &[Option<BitmapId>],
    external_icon: Option<BitmapId>,
) -> Option<UnboxedDragGhost<'a>> {
    if let Some(d) = drag
        && d.active
        && let Some(entry) = entries.get(d.anchor_idx)
    {
        let base = tile_rects_dip
            .get(d.anchor_idx)
            .copied()
            .unwrap_or_else(|| Rect::new(0.0, 0.0, 74.0, 96.0));
        return Some(UnboxedDragGhost {
            rect_dip: Rect::new(
                d.cur_x_dip - d.grab_offset_x,
                d.cur_y_dip - d.grab_offset_y,
                base.width,
                base.height,
            ),
            label: &entry.display_name,
            icon: bitmaps.get(d.anchor_idx).copied().flatten(),
            target_cells_dip: &d.target_cells_dip,
            item_count: d.items.len().max(1),
        });
    }
    external.map(|ext| UnboxedDragGhost {
        rect_dip: Rect::new(
            ext.cursor_local_dip.0 - 37.0,
            ext.cursor_local_dip.1 - 32.0,
            74.0,
            96.0,
        ),
        label: &ext.label,
        icon: external_icon,
        target_cells_dip: &ext.target_cells_dip,
        item_count: ext.item_count.max(1),
    })
}
