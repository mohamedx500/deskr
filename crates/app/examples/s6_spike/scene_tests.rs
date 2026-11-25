//! WARP and viewport-eviction regression tests for `s6_spike`.

use std::time::Instant;

use deskr_features::icon_cache::{IconCache, IconCacheConfig};
use deskr_platform::{DecodedBitmap, SurfacePresentationMode};
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BitmapId, BitmapPixelFormat, BitmapUpload, FrameScene, LayoutDirection, NativeSurfaceHandle,
    NoopRenderer, RendererBackend, SurfaceConfig,
};

use crate::scene_helper::{BOX_H, BOX_W, build_box_scene, verify_box_tiles_drawn};
use crate::stress_bench::{
    VIEWPORT_FRAMES, box_1000_scroll_offset, build_logical_items, populate_viewport_tiles_budgeted,
    seed_cache,
};

fn create_warp_test_box(title: &str) -> (DesktopLayerWindow, D2dRenderer, u64) {
    let cfg = DesktopWindowConfig {
        title: title.to_owned(),
        x: 16,
        y: 16,
        width: BOX_W as i32,
        height: BOX_H as i32,
        presentation: SurfacePresentationMode::DirectComposition,
        corner_radius_px: 12,
    };
    let win = DesktopLayerWindow::create(0, &cfg)
        .unwrap_or_else(|e| panic!("DesktopLayerWindow::create failed: {e}"));
    let mut renderer =
        D2dRenderer::new_warp().unwrap_or_else(|e| panic!("D2dRenderer::new_warp failed: {e}"));
    let surf_id = renderer
        .create_surface(
            NativeSurfaceHandle(win.raw_hwnd()),
            SurfaceConfig {
                width: BOX_W as u32,
                height: BOX_H as u32,
                dpi: 96.0,
                premultiplied_alpha: true,
            },
        )
        .unwrap_or_else(|e| panic!("create_surface failed: {e}"));
    (win, renderer, surf_id)
}

fn upload_solid_test_bitmap(renderer: &mut D2dRenderer) -> BitmapId {
    let pixels: Vec<u8> = vec![0xFF_E0_70_20u32.to_le_bytes(); 48 * 48]
        .into_iter()
        .flatten()
        .collect();
    renderer
        .upload_bitmap(BitmapUpload {
            width: 48,
            height: 48,
            stride: 48 * 4,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels,
        })
        .unwrap_or_else(|e| panic!("upload_bitmap failed: {e}"))
}

#[test]
fn verify_box_tiles_drawn_rejects_empty_and_partial_and_accepts_populated() {
    let (win, mut renderer, surf_id) = create_warp_test_box("deskr_s6_warp_verify_test");
    for (box_idx, dir) in [
        (0usize, LayoutDirection::Ltr),
        (1usize, LayoutDirection::Rtl),
    ] {
        let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, dir, 48);

        build_box_scene(&mut scene, box_idx, &[None; 20], 0.0, 1.0);
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        assert_eq!(
            verify_box_tiles_drawn(win.raw_hwnd(), box_idx, 0.0),
            Ok(false)
        );

        let bmp = upload_solid_test_bitmap(&mut renderer);
        let mut partial = [None; 20];
        partial[0] = Some(bmp);
        partial[5] = Some(bmp);
        build_box_scene(&mut scene, box_idx, &partial, 0.0, 1.0);
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        assert_eq!(
            verify_box_tiles_drawn(win.raw_hwnd(), box_idx, 0.0),
            Ok(false)
        );

        build_box_scene(&mut scene, box_idx, &[Some(bmp); 20], 0.0, 1.0);
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        assert_eq!(
            verify_box_tiles_drawn(win.raw_hwnd(), box_idx, 0.0),
            Ok(true)
        );
    }
    drop(renderer);
    drop(win);
}

#[test]
fn box_1000_scroll_renders_all_20_tiles_with_lru_eviction() {
    let items = build_logical_items();
    let pixels: Vec<u8> = vec![0xFF_E0_70_20u32.to_le_bytes(); 48 * 48]
        .into_iter()
        .flatten()
        .collect();
    let bitmaps = vec![DecodedBitmap {
        width: 48,
        height: 48,
        pixels,
        is_thumbnail: false,
    }];
    let mut noop = NoopRenderer::default();
    let mut cache = IconCache::new(IconCacheConfig {
        max_bytes: 8 * 1024 * 1024,
        max_entries: 512,
        ..IconCacheConfig::default()
    });
    assert!(seed_cache(&mut cache, &items, &bitmaps, &mut noop, 512).is_ok());
    assert!(cache.gpu_len() <= 256);
    let mut tiles: [Option<BitmapId>; 20] = [None; 20];
    let mut min_present = 20usize;
    let mut blank_total = 0usize;

    for frame in 0..VIEWPORT_FRAMES {
        let offset = box_1000_scroll_offset(frame);
        let res = populate_viewport_tiles_budgeted(
            &items[offset..offset + 20],
            &bitmaps,
            &mut cache,
            &mut noop,
            &mut tiles,
            Instant::now(),
        );
        assert!(res.is_ok());
        let present = tiles.iter().filter(|t| t.is_some()).count();
        min_present = min_present.min(present);
        blank_total += 20usize.saturating_sub(present);
    }
    assert_eq!(min_present, 20);
    assert_eq!(blank_total, 0);
    assert_eq!(cache.len(), 512);
    assert!(cache.evictions() > 0);
}
