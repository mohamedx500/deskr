use deskr_core::{DesktopIconStyleConfig, DesktopIconStylePreset};

use super::*;

fn sample_overlay_tiles() -> [UnboxedTileView<'static>; 2] {
    [
        UnboxedTileView {
            rect_dip: Rect::new(14.0, 2.0, 74.0, 96.0),
            label: "Recycle Bin",
            icon: Some(BitmapId(7)),
            is_hovered: false,
            is_selected: true,
            is_drag_source: false,
        },
        UnboxedTileView {
            rect_dip: Rect::new(14.0, 102.0, 74.0, 96.0),
            label: "737569150_122190036902838234_6424535910293847.png",
            icon: None,
            is_hovered: true,
            is_selected: false,
            is_drag_source: false,
        },
    ]
}

fn assert_overlay_scene_invariants(scene: &FrameScene) {
    assert!(scene.validate().is_ok());
    assert!(
        scene
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::FillSuperEllipse { .. }))
    );
    assert!(
        scene
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::DrawText { request } if request.text == "4"))
    );
    let long_bounds: Vec<Rect> = scene
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawText { request }
                if !request.single_line && request.text.starts_with("7375") =>
            {
                Some(request.bounds)
            }
            _ => None,
        })
        .collect();
    assert!(!long_bounds.is_empty() && long_bounds.iter().all(|b| b.height <= 32.5));
}

#[test]
fn overlay_scene_draws_marquee_clamps_two_line_labels_and_draws_multi_drag_badge() {
    let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), false);
    let tiles = sample_overlay_tiles();
    let cells = [
        Rect::new(166.0, 2.0, 74.0, 96.0),
        Rect::new(166.0, 102.0, 74.0, 96.0),
    ];
    let ghost = UnboxedDragGhost {
        rect_dip: Rect::new(200.0, 100.0, 74.0, 96.0),
        label: "Notes.txt",
        icon: Some(BitmapId(7)),
        target_cells_dip: &cells,
        item_count: 4,
    };
    let mut scene = FrameScene::default();
    let style = DesktopIconStyleConfig::defaults_for_preset(DesktopIconStylePreset::AppleStyle);
    build_unboxed_overlay_scene_styled(
        1920.0,
        1032.0,
        &tiles,
        Some(&ghost),
        Some(Rect::new(10.0, 10.0, 180.0, 220.0)),
        &style,
        &tokens,
        LayoutDirection::Ltr,
        "en-US",
        &mut scene,
    );
    assert_overlay_scene_invariants(&scene);
}
