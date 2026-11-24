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
    for y in [58, 66, 74, 82, 90] {
        for x in [28, 36, 44, 52, 60] {
            let px = capture_window_pixel_rgba(hwnd, x, y).map_err(|e| e.to_string())?;
            if (px.0 != 20 || px.1 != 24 || px.2 != 30) && px.3 > 0 {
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
    for (box_idx, dirty_slot) in dirty.iter_mut().enumerate() {
        let pos = box_idx * 20;
        if tile_bitmaps[pos].is_none() {
            let id = if let Some(id) = cache
                .get_bitmap(&keys[pos], renderer)
                .map_err(|e| e.to_string())?
            {
                id
            } else {
                let bmp = WindowsIconProvider
                    .extract_icon(&IconRequest {
                        path: corpus.items[pos].clone(),
                        source_hint: None,
                        target_px: 48,
                        kind: IconRequestKind::IconOrThumbnail,
                        crop_square: false,
                    })
                    .map_err(|e| e.to_string())?;
                cache
                    .insert(keys[pos].clone(), bmp, None, renderer)
                    .map_err(|e| e.to_string())?
            };
            tile_bitmaps[pos] = Some(id);
            dirty_slot.mark_rect(tile_rect(0));
        }
    }
    render_dirty_boxes(renderer, surf_ids, scene, tile_bitmaps, dirty, 1.0)?;
    renderer.commit_batch().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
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
}
