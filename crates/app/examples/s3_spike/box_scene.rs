//! Dirty-region box scene builder and DirectComposition surface helpers for `s3_spike`.

use deskr_features::icon_cache::{IconCache, IconCacheKey};
use deskr_platform::{IconProvider, IconRequest, IconRequestKind, SurfacePresentationMode};
use deskr_platform_windows::desktop_surface::capture_window_pixel_rgba;
use deskr_platform_windows::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BitmapId, Color, DrawOp, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect,
    RendererBackend, SurfaceConfig,
};

use crate::fixture::S3Corpus;

pub const BOX_W: f32 = 420.0;
pub const BOX_H: f32 = 320.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoxDirty {
    Clean,
    Rect(Rect),
    Full,
}

impl BoxDirty {
    pub fn mark_rect(&mut self, add: Rect) {
        *self = match *self {
            Self::Full => Self::Full,
            Self::Clean => Self::Rect(add),
            Self::Rect(cur) => Self::Rect(union_rects(cur, add)),
        };
    }
}

pub fn tile_rect(local_idx: usize) -> Rect {
    let col = (local_idx % 4) as f32;
    let row = (local_idx / 4) as f32;
    Rect::new(20.0 + col * 96.0, 50.0 + row * 52.0, 48.0, 48.0)
}

pub fn union_rects(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    let right = a.right().max(b.right());
    let bottom = a.bottom().max(b.bottom());
    Rect::new(x, y, right - x, bottom - y)
}

pub fn rects_intersect(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

pub fn build_box_bitmap_scene(
    scene: &mut FrameScene,
    tiles: &[Option<BitmapId>],
    active_pulse: f32,
    dirty_rect: Option<Rect>,
) {
    scene.clear_preserving_capacity(BOX_W, BOX_H, LayoutDirection::Ltr);
    scene.dirty_rect = dirty_rect;
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, BOX_W, BOX_H),
        radius: 12.0,
        color: Color::rgba(20, 24, 30, 220),
    });
    for (idx, maybe_id) in tiles.iter().enumerate() {
        if let Some(bitmap) = maybe_id {
            let dest = tile_rect(idx);
            if dirty_rect.is_none_or(|d| rects_intersect(d, dest)) {
                let opacity = if idx == 0 { active_pulse } else { 1.0 };
                scene.push(DrawOp::DrawBitmap {
                    bitmap: *bitmap,
                    dest,
                    opacity,
                });
            }
        }
    }
}

pub fn tile_has_non_bg_pixel(hwnd: isize) -> Result<bool, String> {
    let bg_px = capture_window_pixel_rgba(hwnd, 300, 280).map_err(|e| e.to_string())?;
    if bg_px.3 == 0 {
        return Err("empty-box background pixel at (300, 280) has zero alpha".to_owned());
    }
    let bg_rgb = (bg_px.0, bg_px.1, bg_px.2);
    for tile_idx in [0usize, 5, 19] {
        if !single_tile_differs_from_bg(hwnd, tile_idx, bg_rgb)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn single_tile_differs_from_bg(
    hwnd: isize,
    tile_idx: usize,
    bg_rgb: (u8, u8, u8),
) -> Result<bool, String> {
    let rect = tile_rect(tile_idx);
    let x0 = rect.x as i32;
    let y0 = rect.y as i32;
    for dy in [8, 16, 24, 32, 40] {
        for dx in [8, 16, 24, 32, 40] {
            let px =
                capture_window_pixel_rgba(hwnd, x0 + dx, y0 + dy).map_err(|e| e.to_string())?;
            if (px.0, px.1, px.2) != bg_rgb && px.3 > 0 {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

pub fn create_three_boxes(root_hwnd: isize) -> Result<Vec<DesktopLayerWindow>, String> {
    let mut out = Vec::with_capacity(3);
    for (idx, x) in [100i32, 540, 980].into_iter().enumerate() {
        let cfg = DesktopWindowConfig {
            title: format!("deskr_s3_box_{idx}"),
            x,
            y: 120,
            width: BOX_W as i32,
            height: BOX_H as i32,
            presentation: SurfacePresentationMode::DirectComposition,
            corner_radius_px: 12,
        };
        out.push(DesktopLayerWindow::create(root_hwnd, &cfg).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn init_d2d_surfaces(
    windows: &[DesktopLayerWindow],
) -> Result<(D2dRenderer, Vec<u64>), String> {
    let mut renderer = D2dRenderer::new().map_err(|e| e.to_string())?;
    let mut ids = Vec::with_capacity(windows.len());
    for win in windows {
        let id = renderer
            .create_surface(
                NativeSurfaceHandle(win.raw_hwnd()),
                SurfaceConfig {
                    width: BOX_W as u32,
                    height: BOX_H as u32,
                    dpi: win.current_dpi().max(96) as f32,
                    premultiplied_alpha: true,
                },
            )
            .map_err(|e| e.to_string())?;
        ids.push(id);
    }
    Ok((renderer, ids))
}

pub fn render_dirty_boxes(
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
    scene: &mut FrameScene,
    tile_bitmaps: &[Option<BitmapId>],
    dirty: &mut [BoxDirty; 3],
    active_pulse: f32,
) -> Result<(), String> {
    for (box_idx, &surf_id) in surf_ids.iter().enumerate() {
        let dirty_rect = match dirty[box_idx] {
            BoxDirty::Clean => continue,
            BoxDirty::Full => None,
            BoxDirty::Rect(r) => Some(r),
        };
        let pulse = if box_idx == 0 { active_pulse } else { 1.0 };
        build_box_bitmap_scene(
            scene,
            &tile_bitmaps[box_idx * 20..(box_idx + 1) * 20],
            pulse,
            dirty_rect,
        );
        renderer
            .render_frame_deferred(surf_id, scene)
            .map_err(|e| e.to_string())?;
        dirty[box_idx] = BoxDirty::Clean;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn ensure_boxes_drawn(
    renderer: &mut D2dRenderer,
    surf_ids: &[u64],
    cache: &mut IconCache,
    keys: &[IconCacheKey],
    corpus: &S3Corpus,
    tile_bitmaps: &mut [Option<BitmapId>],
    dirty: &mut [BoxDirty; 3],
    scene: &mut FrameScene,
) -> Result<(), String> {
    if tile_bitmaps.len() != 60 || keys.len() != 60 || corpus.items.len() != 60 {
        return Err(format!(
            "expected 60 tiles/keys/items, got {}/{}/{}",
            tile_bitmaps.len(),
            keys.len(),
            corpus.items.len()
        ));
    }
    for pos in 0..tile_bitmaps.len() {
        if tile_bitmaps[pos].is_none() {
            let id = backfill_tile_bitmap(renderer, cache, &keys[pos], &corpus.items[pos])?;
            tile_bitmaps[pos] = Some(id);
            dirty[pos / 20].mark_rect(tile_rect(pos % 20));
        }
    }
    if !tile_bitmaps.iter().all(Option::is_some) {
        return Err("all 60 tile_bitmaps must be populated before draw".to_owned());
    }
    render_dirty_boxes(renderer, surf_ids, scene, tile_bitmaps, dirty, 1.0)?;
    renderer.commit_batch().map_err(|e| e.to_string())
}

fn backfill_tile_bitmap(
    renderer: &mut D2dRenderer,
    cache: &mut IconCache,
    key: &IconCacheKey,
    path: &std::path::Path,
) -> Result<BitmapId, String> {
    if let Some(id) = cache.get_bitmap(key, renderer).map_err(|e| e.to_string())? {
        return Ok(id);
    }
    let bmp = WindowsIconProvider
        .extract_icon(&IconRequest {
            path: path.to_path_buf(),
            source_hint: None,
            target_px: 48,
            kind: IconRequestKind::IconOrThumbnail,
            crop_square: false,
        })
        .map_err(|e| e.to_string())?;
    cache
        .insert(key.clone(), bmp, None, renderer)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use deskr_ui_kit::{BitmapPixelFormat, BitmapUpload};

    use super::*;

    #[test]
    fn dirty_tracking_unions_and_filters_intersecting_tiles() {
        let mut dirty = BoxDirty::Clean;
        let r0 = tile_rect(0);
        let r5 = tile_rect(5);
        dirty.mark_rect(r0);
        dirty.mark_rect(r5);
        assert_eq!(dirty, BoxDirty::Rect(union_rects(r0, r5)));

        dirty = BoxDirty::Full;
        dirty.mark_rect(r0);
        assert_eq!(dirty, BoxDirty::Full);

        let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 8);
        let mut tiles = [None; 20];
        tiles[0] = Some(BitmapId(1));
        tiles[1] = Some(BitmapId(2));
        build_box_bitmap_scene(&mut scene, &tiles, 0.95, Some(r0));
        assert_eq!(scene.dirty_rect, Some(r0));
        assert_eq!(scene.ops.len(), 2);
    }

    fn create_warp_test_box() -> (DesktopLayerWindow, D2dRenderer, u64) {
        let cfg = DesktopWindowConfig {
            title: "deskr_s3_warp_box_test".to_owned(),
            x: -32_000,
            y: -32_000,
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
        let pixels = vec![0xFF_E0_70_20u32.to_le_bytes(); 48 * 48]
            .into_iter()
            .flatten()
            .collect::<Vec<u8>>();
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
    fn tile_has_non_bg_pixel_is_false_on_empty_and_true_with_icons() {
        let (win, mut renderer, surf_id) = create_warp_test_box();
        let mut scene = FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 32);

        build_box_bitmap_scene(&mut scene, &[None; 20], 1.0, None);
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        assert_eq!(tile_has_non_bg_pixel(win.raw_hwnd()), Ok(false));

        let bmp = upload_solid_test_bitmap(&mut renderer);
        let mut partial_tiles = [None; 20];
        partial_tiles[0] = Some(bmp);
        build_box_bitmap_scene(&mut scene, &partial_tiles, 1.0, None);
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        assert_eq!(tile_has_non_bg_pixel(win.raw_hwnd()), Ok(false));

        build_box_bitmap_scene(&mut scene, &[Some(bmp); 20], 1.0, None);
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        assert_eq!(tile_has_non_bg_pixel(win.raw_hwnd()), Ok(true));

        drop(renderer);
        drop(win);
    }
}
