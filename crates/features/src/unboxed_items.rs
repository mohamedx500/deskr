//! Pure computation and click-through grid layout for unboxed desktop items (`ADR-0008`).

use std::collections::BTreeSet;

use deskr_core::{DesktopDocument, IconSourceKey, RectI32, normalize_path_key};
use deskr_platform::ScannedEntry;

/// Computes `unboxed_items = desktop_entries \ boxed_items` deterministically.
///
/// Matches against both rename-resilient `IconSourceKey` (`FileId`) and normalized path keys,
/// deduplicating identical items across User Desktop and Public Desktop scans.
#[must_use]
pub fn compute_unboxed_items(
    desktop_entries: &[ScannedEntry],
    doc: &DesktopDocument,
) -> Vec<ScannedEntry> {
    let mut boxed_sources: BTreeSet<&IconSourceKey> = BTreeSet::new();
    let mut boxed_paths: BTreeSet<String> = BTreeSet::new();
    for item in doc.state().items.values() {
        boxed_sources.insert(&item.source);
        boxed_paths.insert(normalize_path_key(&item.path));
    }

    let mut seen_paths = BTreeSet::new();
    let mut out = Vec::new();
    for entry in desktop_entries {
        let norm = normalize_path_key(&entry.path.to_string_lossy());
        if boxed_sources.contains(&entry.source) || boxed_paths.contains(&norm) {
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

/// Computes column-major desktop-icon tile rects in monitor-local pixels for `WM_NCHITTEST` hit-testing.
///
/// Any point outside these returned rects yields `HTTRANSPARENT` on the unboxed overlay window.
#[must_use]
pub fn layout_unboxed_grid(
    items: &[ScannedEntry],
    work_area_px: RectI32,
    dpi: u32,
) -> Vec<(usize, RectI32)> {
    if items.is_empty() || work_area_px.width <= 0 || work_area_px.height <= 0 {
        return Vec::new();
    }
    let scale = dpi.max(96) as i32;
    let scale_px = |dip: i32| ((dip * scale) + 48) / 96;
    let margin = scale_px(12);
    let cell_w = scale_px(84).max(32);
    let cell_h = scale_px(92).max(32);
    let gap = scale_px(8);

    let usable_h = (work_area_px.height - margin * 2).max(cell_h);
    let rows_per_col = ((usable_h + gap) / (cell_h + gap)).max(1) as usize;
    let max_cols =
        (((work_area_px.width - margin * 2).max(cell_w) + gap) / (cell_w + gap)).max(1) as usize;

    let mut rects = Vec::with_capacity(items.len());
    for (idx, _) in items.iter().enumerate() {
        let col = idx / rows_per_col;
        if col >= max_cols {
            break;
        }
        let row = idx % rows_per_col;
        let x = margin + (col as i32) * (cell_w + gap);
        let y = margin + (row as i32) * (cell_h + gap);
        rects.push((
            idx,
            RectI32 {
                x,
                y,
                width: cell_w,
                height: cell_h,
            },
        ));
    }
    rects
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use deskr_core::{BoxPlacement, ItemKind, ItemMetadata, ItemObservation, RectDip};

    use super::*;

    fn scan_entry(name: &str, path: &str, file_id: Option<u64>) -> ScannedEntry {
        ScannedEntry {
            source: match file_id {
                Some(id) => IconSourceKey::FileId {
                    volume_serial: 1,
                    file_id: u128::from(id),
                },
                None => IconSourceKey::Path(path.to_owned()),
            },
            path: PathBuf::from(path),
            file_name: name.to_owned(),
            extension: String::new(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
            is_hidden: false,
            is_system: false,
            is_directory: false,
        }
    }

    fn sample_boxed_doc() -> DesktopDocument {
        let mut doc = DesktopDocument::new(8);
        let pl = BoxPlacement {
            monitor_id: "MON1".into(),
            rect_dip: RectDip {
                x: 20.0,
                y: 20.0,
                width: 300.0,
                height: 200.0,
            },
            z_order: 0,
            frozen: false,
            rolled_up: false,
            visible: true,
            ..BoxPlacement::default()
        };
        let (_b_id, tab_id) = doc.create_box("Work", "All", pl).expect("create_box");
        let obs = ItemObservation {
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: 10,
            },
            path: r"C:\Users\u\Desktop\boxed.txt".into(),
            display_name: "boxed.txt".into(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        };
        doc.add_item(tab_id, obs, 100).expect("add_item");
        doc
    }

    #[test]
    fn unboxed_items_excludes_boxed_by_source_and_path_and_lays_out_grid() {
        let doc = sample_boxed_doc();

        let desktop = vec![
            scan_entry(
                "boxed.txt",
                r"C:\Users\u\Desktop\renamed_boxed.txt",
                Some(10),
            ),
            scan_entry("notes.txt", r"C:\Users\u\Desktop\notes.txt", Some(20)),
            scan_entry("notes.txt", r"C:\Users\u\Desktop\notes.txt", Some(20)),
            scan_entry("alpha.lnk", r"C:\Users\Public\Desktop\alpha.lnk", Some(30)),
        ];
        let unboxed = compute_unboxed_items(&desktop, &doc);
        assert_eq!(unboxed.len(), 2);
        assert_eq!(unboxed[0].file_name, "alpha.lnk");
        assert_eq!(unboxed[1].file_name, "notes.txt");

        let work = RectI32 {
            x: 0,
            y: 0,
            width: 1920,
            height: 1032,
        };
        let rects = layout_unboxed_grid(&unboxed, work, 96);
        assert_eq!(rects.len(), 2);
        assert!(rects[0].1.y < rects[1].1.y);
    }
}
