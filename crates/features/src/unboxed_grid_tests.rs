use std::path::PathBuf;

use deskr_core::{DesktopDocument, JournaledDesktopItem, RectI32, ShellItemIdentity};

use crate::unboxed_grid::DesktopGridSpec;
use crate::unboxed_items::compute_unboxed_entries;

#[test]
fn users_files_clsid_virtual_item_is_preserved_in_unboxed_entries() {
    let doc = DesktopDocument::new(4);
    let shell_items = [
        JournaledDesktopItem {
            identity: ShellItemIdentity::virtual_shell("::{59031A47-3F72-44A7-89C5-5595FE6B30EE}"),
            display_name: "MOHAMMAD RABIE".into(),
            original_pos_px: Some((14, 202)),
            monitor_id: Some("MON1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
        JournaledDesktopItem {
            identity: ShellItemIdentity::virtual_shell("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
            display_name: "This PC".into(),
            original_pos_px: Some((14, 402)),
            monitor_id: Some("MON1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
        JournaledDesktopItem {
            identity: ShellItemIdentity::virtual_shell("::{645FF040-5081-101B-9F08-00AA002F954E}"),
            display_name: "Recycle Bin".into(),
            original_pos_px: Some((14, 602)),
            monitor_id: Some("MON1".into()),
            dpi: 96,
            hidden_in_box: None,
        },
    ];
    let entries = compute_unboxed_entries(&[], &shell_items, &doc);
    assert_eq!(entries.len(), 3);
    let uf = entries
        .iter()
        .find(|e| e.display_name == "MOHAMMAD RABIE")
        .expect("User's Files entry must be preserved");
    assert_eq!(
        uf.path,
        PathBuf::from("::{59031A47-3F72-44A7-89C5-5595FE6B30EE}")
    );
    assert_eq!(uf.original_pos_px, Some((14, 202)));
}

#[test]
fn native_metrics_grid_matches_small_medium_large_icon_sizes_with_zero_shift() {
    let work = RectI32::new(0, 0, 1920, 1032);
    for (dpi, icon_sz, spacing, pos) in [
        (96u32, 32i32, (76i32, 84i32), (22i32, 2i32)),
        (96, 48, (76, 100), (14, 2)),
        (96, 96, (124, 148), (14, 2)),
        (144, 72, (114, 150), (21, 3)),
    ] {
        let g = DesktopGridSpec::from_native_metrics(work, dpi, icon_sz, Some(spacing), &[pos]);
        assert_eq!(g.icon_size_px, icon_sz);
        assert_eq!((g.step_x_px, g.step_y_px), spacing);
        assert_eq!(g.cell_screen_origin(0, 0), pos);
        assert_eq!(g.icon_rect(0, 0).x, pos.0);
        assert_eq!(g.icon_rect(0, 0).width, icon_sz);
        assert_eq!(g.icon_rect(0, 0).height, icon_sz);
        assert_eq!(g.tile_rect_to_cell(g.cell_rect(2, 3)), (2, 3));
    }
}
