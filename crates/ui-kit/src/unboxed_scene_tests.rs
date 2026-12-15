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
    let long_bounds: Vec<(Rect, bool)> = scene
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::DrawText { request } if request.text.starts_with("7375") => {
                Some((request.bounds, request.single_line))
            }
            _ => None,
        })
        .collect();
    assert!(
        !long_bounds.is_empty()
            && long_bounds
                .iter()
                .all(|&(b, sl)| sl && b.height <= 16.5 && (b.width - 74.0).abs() < 0.01)
    );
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

fn render_single_tile_scene(
    tile_rect: Rect,
    label: &str,
    metrics: &UnboxedOverlayMetrics,
) -> FrameScene {
    let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), false);
    let style = DesktopIconStyleConfig::default();
    let tile = [UnboxedTileView {
        rect_dip: tile_rect,
        label,
        icon: Some(BitmapId(9)),
        is_hovered: false,
        is_selected: false,
        is_drag_source: false,
    }];
    let mut scene = FrameScene::default();
    build_unboxed_overlay_scene_with_metrics(
        1920.0,
        1032.0,
        &tile,
        None,
        None,
        &style,
        metrics,
        &tokens,
        LayoutDirection::Ltr,
        "en-US",
        &mut scene,
    );
    scene
}

#[test]
fn overlay_scene_with_metrics_matches_live_icon_size_position_and_title_font() {
    let metrics = UnboxedOverlayMetrics {
        icon_size_dip: 48.0,
        icon_top_pad_dip: 6.0,
        label_gap_dip: 4.0,
        label_font_family: "Segoe UI".to_owned(),
        label_font_size_dip: 12.0,
        label_font_weight: FontWeight::Regular,
        opaque_cover: None,
    };
    let scene =
        render_single_tile_scene(Rect::new(1.0, 0.0, 74.0, 96.0), "MOHAMMAD RABIE", &metrics);
    let bmp_dest = scene
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::DrawBitmap { dest, .. } => Some(*dest),
            _ => None,
        })
        .expect("bitmap draw op");
    assert_eq!(bmp_dest, Rect::new(14.0, 6.0, 48.0, 48.0));
    let label_style = scene
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::DrawText { request } if request.text == "MOHAMMAD RABIE" => Some(request),
            _ => None,
        })
        .expect("label draw op");
    assert_eq!(label_style.style.font_family, "Segoe UI");
    assert_eq!(label_style.style.font_size, 12.0);
    assert_eq!(label_style.style.weight, FontWeight::Regular);
    assert!(!label_style.single_line);
    assert_eq!(label_style.bounds.width, 74.0);

    let large_metrics = UnboxedOverlayMetrics {
        icon_size_dip: 96.0,
        ..metrics
    };
    let large_scene =
        render_single_tile_scene(Rect::new(1.0, 0.0, 122.0, 144.0), "This PC", &large_metrics);
    let large_dest = large_scene
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::DrawBitmap { dest, .. } => Some(*dest),
            _ => None,
        })
        .expect("large bitmap draw op");
    assert_eq!(large_dest, Rect::new(14.0, 6.0, 96.0, 96.0));
}

#[test]
fn explorer_single_token_and_hyphenated_labels_do_not_rewrap() {
    let metrics = UnboxedOverlayMetrics {
        label_font_family: "Segoe UI".to_owned(),
        ..UnboxedOverlayMetrics::default()
    };
    let hyph_scene =
        render_single_tile_scene(Rect::new(1.0, 0.0, 74.0, 96.0), "deskr-preview", &metrics);
    let hyph_req = hyph_scene
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::DrawText { request } if request.text == "deskr-preview" => Some(request),
            _ => None,
        })
        .expect("hyphenated label draw op");
    assert!(hyph_req.single_line);
    assert_eq!(hyph_req.bounds.width, 74.0);
}

#[test]
fn overlay_scene_opaque_cover_draws_wallpaper_before_icon_tiles() {
    let transparent =
        render_single_tile_scene(Rect::new(1.0, 0.0, 74.0, 96.0), "Note", &Default::default());
    assert!(
        !matches!(
            transparent.ops.first(),
            Some(DrawOp::FillRoundedRect { rect, .. }) if (rect.width - 1920.0).abs() < 0.01
        ),
        "transparent overlay must not paint a full-bleed cover rect"
    );

    let cover_metrics = UnboxedOverlayMetrics {
        opaque_cover: Some(UnboxedOpaqueCover {
            bg_color: Color::rgb(12, 18, 28),
            wallpaper: Some(BitmapId(42)),
        }),
        ..UnboxedOverlayMetrics::default()
    };
    let covered = render_single_tile_scene(Rect::new(1.0, 0.0, 74.0, 96.0), "Note", &cover_metrics);
    assert!(covered.validate().is_ok());
    assert!(matches!(
        covered.ops.first(),
        Some(DrawOp::FillRoundedRect { rect, radius, color })
            if *rect == Rect::new(0.0, 0.0, 1920.0, 1032.0)
                && *radius == 0.0
                && *color == Color::rgb(12, 18, 28)
    ));
    assert!(matches!(
        covered.ops.get(1),
        Some(DrawOp::DrawBitmap { bitmap, dest, opacity })
            if *bitmap == BitmapId(42)
                && *dest == Rect::new(0.0, 0.0, 1920.0, 1032.0)
                && (*opacity - 1.0).abs() < 1e-6
    ));
    let tile_idx = covered
        .ops
        .iter()
        .position(|op| matches!(op, DrawOp::DrawBitmap { bitmap, .. } if *bitmap == BitmapId(9)))
        .expect("icon tile bitmap op");
    assert!(
        tile_idx > 1,
        "icon tiles must render strictly above opaque cover"
    );
}
