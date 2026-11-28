//! Pure-Rust 3-pass separable `O(W * H)` premultiplied BGRA8 box blur and cache key hashing.

use crate::layout::RectI32;
use crate::preblur::{
    MAX_PREBLUR_RADIUS_PX, PreblurCacheKeyInput, PreblurCropPlan, WallpaperPosition, empty_plan,
    map_intersection_to_canvas,
};

/// Computes a deterministic 32-character lowercase hex cache key (`128-bit` dual FNV-1a).
#[must_use]
pub fn compute_preblur_cache_key(input: &PreblurCacheKeyInput<'_>) -> String {
    let h1 = hash_key_with_seed(0xcbf2_9ce4_8422_2325, input);
    let h2 = hash_key_with_seed(0x9e37_79b9_7f4a_7c15, input);
    format!("{h1:016x}{h2:016x}")
}

fn hash_key_with_seed(seed: u64, input: &PreblurCacheKeyInput<'_>) -> u64 {
    let mut h = seed;
    feed_bytes(&mut h, input.wallpaper_path.as_bytes());
    feed_u8(&mut h, 0xFF);
    feed_u64(&mut h, input.mtime_epoch_secs);
    feed_u64(&mut h, input.file_size_bytes);
    feed_rect(&mut h, input.monitor_bounds_px);
    feed_rect(&mut h, input.target_rect_px);
    feed_u64(&mut h, u64::from(input.dpi));
    feed_u64(&mut h, u64::from(input.blur_radius_px));
    feed_u8(&mut h, position_tag(input.position));
    feed_u64(&mut h, u64::from(input.bg_rgb & 0x00FF_FFFF));
    h
}

const fn position_tag(pos: WallpaperPosition) -> u8 {
    match pos {
        WallpaperPosition::Center => 1,
        WallpaperPosition::Tile => 2,
        WallpaperPosition::Stretch => 3,
        WallpaperPosition::Fit => 4,
        WallpaperPosition::Fill => 5,
        WallpaperPosition::Span => 6,
    }
}

fn feed_rect(h: &mut u64, r: RectI32) {
    feed_i32(h, r.x);
    feed_i32(h, r.y);
    feed_i32(h, r.width);
    feed_i32(h, r.height);
}

fn feed_i32(h: &mut u64, v: i32) {
    feed_bytes(h, &v.to_le_bytes());
}

fn feed_u64(h: &mut u64, v: u64) {
    feed_bytes(h, &v.to_le_bytes());
}

fn feed_u8(h: &mut u64, b: u8) {
    *h ^= u64::from(b);
    *h = h.wrapping_mul(0x0100_0000_01b3);
}

fn feed_bytes(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        feed_u8(h, b);
    }
}

/// Applies an `O(W * H)` 3-pass separable sliding-window box blur in-place to premultiplied BGRA8 pixels.
///
/// Edge pixels are clamped (replicated) so image brightness does not darken toward borders, and RGB
/// channels are clamped `<= alpha` on output to preserve valid premultiplied alpha.
pub fn blur_premul_bgra8(pixels: &mut [u8], width: u32, height: u32, radius_px: u32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || radius_px == 0 || pixels.len() != w.saturating_mul(h).saturating_mul(4) {
        return;
    }
    let r = radius_px.min(MAX_PREBLUR_RADIUS_PX).min(width.max(height)) as usize;
    let mut scratch = vec![0u8; pixels.len()];
    for _ in 0..3 {
        box_blur_horiz(pixels, &mut scratch, w, h, r);
        box_blur_vert(&scratch, pixels, w, h, r);
    }
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = px[3];
        px[0] = px[0].min(a);
        px[1] = px[1].min(a);
        px[2] = px[2].min(a);
    }
}

fn box_blur_horiz(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as u64;
    let half = win / 2;
    for y in 0..h {
        let row = y * w * 4;
        let mut sum = [0u64; 4];
        for offset in -(r as isize)..=(r as isize) {
            let sx = offset.clamp(0, (w - 1) as isize) as usize;
            let idx = row + sx * 4;
            for c in 0..4 {
                sum[c] += u64::from(src[idx + c]);
            }
        }
        for x in 0..w {
            let d_idx = row + x * 4;
            for c in 0..4 {
                dst[d_idx + c] = ((sum[c] + half) / win).min(255) as u8;
            }
            let out_x = x.saturating_sub(r);
            let in_x = (x + r + 1).min(w - 1);
            let o_idx = row + out_x * 4;
            let i_idx = row + in_x * 4;
            for c in 0..4 {
                sum[c] = sum[c] + u64::from(src[i_idx + c]) - u64::from(src[o_idx + c]);
            }
        }
    }
}

fn box_blur_vert(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let win = (2 * r + 1) as u64;
    let half = win / 2;
    let stride = w * 4;
    for x in 0..w {
        let col = x * 4;
        let mut sum = [0u64; 4];
        for offset in -(r as isize)..=(r as isize) {
            let sy = offset.clamp(0, (h - 1) as isize) as usize;
            let idx = sy * stride + col;
            for c in 0..4 {
                sum[c] += u64::from(src[idx + c]);
            }
        }
        for y in 0..h {
            let d_idx = y * stride + col;
            for c in 0..4 {
                dst[d_idx + c] = ((sum[c] + half) / win).min(255) as u8;
            }
            let out_y = y.saturating_sub(r);
            let in_y = (y + r + 1).min(h - 1);
            let o_idx = out_y * stride + col;
            let i_idx = in_y * stride + col;
            for c in 0..4 {
                sum[c] = sum[c] + u64::from(src[i_idx + c]) - u64::from(src[o_idx + c]);
            }
        }
    }
}

struct TileGeom {
    img_w: u32,
    img_h: u32,
    mon_w: u32,
    mon_h: u32,
    tw: u32,
    th: u32,
    vis_w: u32,
    vis_h: u32,
    local_x0: u32,
    local_y0: u32,
    fit_x: bool,
    fit_y: bool,
}

pub(crate) fn plan_tile(
    img_w: u32,
    img_h: u32,
    mon: RectI32,
    target: RectI32,
    canvas_w: u32,
    canvas_h: u32,
    scaled_blur_radius: u32,
) -> PreblurCropPlan {
    let (tx0, ty0) = (target.x, target.y);
    let (tw, th) = (target.width.max(1), target.height.max(1));
    let ix0 = tx0.max(mon.x);
    let iy0 = ty0.max(mon.y);
    let ix1 = tx0.saturating_add(tw).min(mon.x.saturating_add(mon.width));
    let iy1 = ty0.saturating_add(th).min(mon.y.saturating_add(mon.height));
    if ix1 <= ix0 || iy1 <= iy0 {
        return empty_plan(canvas_w, canvas_h, scaled_blur_radius);
    }
    let vis_w = (ix1 - ix0) as u32;
    let vis_h = (iy1 - iy0) as u32;
    let local_x0 = (ix0 - mon.x).rem_euclid(img_w as i32) as u32;
    let local_y0 = (iy0 - mon.y).rem_euclid(img_h as i32) as u32;
    let dest_paste_px = map_intersection_to_canvas(
        tx0 as f64, ty0 as f64, tw as f64, th as f64, canvas_w, canvas_h, ix0 as f64, iy0 as f64,
        ix1 as f64, iy1 as f64,
    );
    let fit_x = local_x0.saturating_add(vis_w) <= img_w;
    let fit_y = local_y0.saturating_add(vis_h) <= img_h;
    if fit_x && fit_y {
        return tile_single_crop(
            local_x0,
            local_y0,
            vis_w,
            vis_h,
            canvas_w,
            canvas_h,
            dest_paste_px,
            scaled_blur_radius,
        );
    }
    let geom = TileGeom {
        img_w,
        img_h,
        mon_w: mon.width as u32,
        mon_h: mon.height as u32,
        tw: tw as u32,
        th: th as u32,
        vis_w,
        vis_h,
        local_x0,
        local_y0,
        fit_x,
        fit_y,
    };
    plan_tile_repeat(geom, canvas_w, canvas_h, dest_paste_px, scaled_blur_radius)
}

#[allow(clippy::too_many_arguments)]
fn tile_single_crop(
    local_x0: u32,
    local_y0: u32,
    vis_w: u32,
    vis_h: u32,
    canvas_w: u32,
    canvas_h: u32,
    dest_paste_px: RectI32,
    scaled_blur_radius: u32,
) -> PreblurCropPlan {
    PreblurCropPlan {
        src_crop_px: RectI32 {
            x: local_x0 as i32,
            y: local_y0 as i32,
            width: vis_w as i32,
            height: vis_h as i32,
        },
        canvas_w,
        canvas_h,
        dest_paste_px,
        tile_patch_px: (
            dest_paste_px.width.max(0) as u32,
            dest_paste_px.height.max(0) as u32,
        ),
        tile_phase_px: (0, 0),
        tile_repeat: false,
        scaled_blur_radius,
    }
}

fn plan_tile_repeat(
    g: TileGeom,
    canvas_w: u32,
    canvas_h: u32,
    dest_paste_px: RectI32,
    scaled_blur_radius: u32,
) -> PreblurCropPlan {
    let cx = (canvas_w as f64) / (g.tw.max(1) as f64);
    let cy = (canvas_h as f64) / (g.th.max(1) as f64);
    let (src_x, crop_w, tile_w, phase_x) = repeat_axis_plan(
        g.img_w,
        g.mon_w,
        g.vis_w,
        g.local_x0,
        g.fit_x,
        cx,
        dest_paste_px.width,
    );
    let (src_y, crop_h, tile_h, phase_y) = repeat_axis_plan(
        g.img_h,
        g.mon_h,
        g.vis_h,
        g.local_y0,
        g.fit_y,
        cy,
        dest_paste_px.height,
    );
    PreblurCropPlan {
        src_crop_px: RectI32 {
            x: src_x as i32,
            y: src_y as i32,
            width: crop_w as i32,
            height: crop_h as i32,
        },
        canvas_w,
        canvas_h,
        dest_paste_px,
        tile_patch_px: (tile_w, tile_h),
        tile_phase_px: (phase_x, phase_y),
        tile_repeat: true,
        scaled_blur_radius,
    }
}

fn repeat_axis_plan(
    img_len: u32,
    mon_len: u32,
    vis_len: u32,
    local_0: u32,
    fit: bool,
    canvas_scale: f64,
    dest_len: i32,
) -> (u32, u32, u32, i32) {
    if fit {
        (local_0, vis_len, dest_len.max(1) as u32, 0)
    } else {
        let crop_len = img_len.min(mon_len).max(1);
        let tile_len = ((crop_len as f64) * canvas_scale).round().max(1.0) as u32;
        let phase = (((local_0 as f64) * canvas_scale).round() as i32).rem_euclid(tile_len as i32);
        (0, crop_len, tile_len, phase)
    }
}
