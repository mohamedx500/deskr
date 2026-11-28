//! Tests for Windows WIC pre-blur codec.

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::{RectI32, WallpaperPosition};
use deskr_platform::{PlatformError, PreblurCodec, PreblurJobSpec};

use crate::wic_preblur::{StaComGuard, WindowsPreblurCodec, create_wic_factory};
use crate::wic_preblur_io::encode_png_file;

#[test]
fn wic_preblur_encodes_and_decodes_png_roundtrip_without_temp_files() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("deskr_wic_test_{}_{stamp}", std::process::id()));
    assert!(fs::create_dir_all(&dir).is_ok());
    let src_png = dir.join("src.png");
    let out_png = dir.join("blurred.png");

    let codec = WindowsPreblurCodec;
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory().expect("factory");
    let mut src_pixels = Vec::with_capacity(128 * 128 * 4);
    for y in 0..128u32 {
        for x in 0..128u32 {
            let b = ((x * 2) & 0xFF) as u8;
            let g = ((y * 2) & 0xFF) as u8;
            src_pixels.extend_from_slice(&[b, g, 180, 255]);
        }
    }
    encode_png_file(&factory, &src_png, 128, 128, &src_pixels).expect("write src png");

    let spec = PreblurJobSpec {
        wallpaper_path: src_png,
        out_png_path: out_png.clone(),
        monitor_bounds_px: RectI32 {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        target_rect_px: RectI32 {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        dpi: 96,
        blur_radius_px: 16,
        position: WallpaperPosition::Fill,
        bg_rgb: 0x102030,
        max_edge_px: 480,
    };
    codec.build_blurred_cache_png(&spec).expect("build preblur");
    assert!(out_png.is_file());

    let decoded = codec
        .decode_cached_png_bgra(&out_png)
        .expect("decode cached");
    assert_eq!(decoded.width, 480);
    assert_eq!(decoded.height, 270);
    assert!(decoded.is_valid_premultiplied());

    let leftover_tmp = fs::read_dir(&dir)
        .expect("read dir")
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
    assert!(!leftover_tmp);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wic_preblur_tile_clips_oversized_4k_wallpaper_without_bleeding_offscreen_quadrants() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("deskr_wic_tile_{}_{stamp}", std::process::id()));
    fs::create_dir_all(&dir).expect("mkdir");
    let src_png = dir.join("quad_4k.png");
    let out_png = dir.join("tile_blurred.png");

    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory().expect("factory");
    let mut pixels = vec![0u8; 3840 * 2160 * 4];
    for y in 0..2160usize {
        for x in 0..3840usize {
            let off = (y * 3840 + x) * 4;
            if x < 1920 && y < 1080 {
                pixels[off..off + 4].copy_from_slice(&[255, 0, 0, 255]); // pure blue
            } else {
                pixels[off..off + 4].copy_from_slice(&[0, 0, 255, 255]); // pure red
            }
        }
    }
    encode_png_file(&factory, &src_png, 3840, 2160, &pixels).expect("write 4k png");

    let mon = RectI32 {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    let spec = PreblurJobSpec {
        wallpaper_path: src_png,
        out_png_path: out_png.clone(),
        monitor_bounds_px: mon,
        target_rect_px: mon,
        dpi: 96,
        blur_radius_px: 12,
        position: WallpaperPosition::Tile,
        bg_rgb: 0x000000,
        max_edge_px: 960,
    };
    let codec = WindowsPreblurCodec;
    codec.build_blurred_cache_png(&spec).expect("build tile");
    let decoded = codec.decode_cached_png_bgra(&out_png).expect("decode tile");
    assert_eq!((decoded.width, decoded.height), (480, 270));
    for px in decoded.pixels.as_chunks::<4>().0 {
        assert_eq!(px, &[255, 0, 0, 255], "off-screen red leaked into Tile");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn wic_preblur_tile_clips_width_and_repeats_height_when_partially_oversized() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("deskr_wic_ptile_{}_{stamp}", std::process::id()));
    fs::create_dir_all(&dir).expect("mkdir");
    let src_png = dir.join("partial_tile.png");
    let out_png = dir.join("partial_tile_out.png");

    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory().expect("factory");
    let mut pixels = vec![0u8; 512 * 128 * 4];
    for y in 0..128usize {
        for x in 0..512usize {
            let off = (y * 512 + x) * 4;
            if x < 256 {
                pixels[off..off + 4].copy_from_slice(&[255, 0, 0, 255]);
            } else {
                pixels[off..off + 4].copy_from_slice(&[0, 0, 255, 255]);
            }
        }
    }
    encode_png_file(&factory, &src_png, 512, 128, &pixels).expect("write partial png");

    let mon = RectI32 {
        x: 0,
        y: 0,
        width: 256,
        height: 256,
    };
    let spec = PreblurJobSpec {
        wallpaper_path: src_png,
        out_png_path: out_png.clone(),
        monitor_bounds_px: mon,
        target_rect_px: mon,
        dpi: 96,
        blur_radius_px: 4,
        position: WallpaperPosition::Tile,
        bg_rgb: 0x000000,
        max_edge_px: 256,
    };
    let codec = WindowsPreblurCodec;
    codec.build_blurred_cache_png(&spec).expect("build partial");
    let decoded = codec
        .decode_cached_png_bgra(&out_png)
        .expect("decode partial");
    assert_eq!((decoded.width, decoded.height), (64, 64));
    for px in decoded.pixels.as_chunks::<4>().0 {
        assert_eq!(px, &[255, 0, 0, 255], "right-half red leaked into Tile");
    }
    let _ = fs::remove_dir_all(&dir);
}

fn make_temp_dir(prefix: &str) -> Result<std::path::PathBuf, PlatformError> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{stamp}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
    Ok(dir)
}

fn build_and_decode_tile(
    dir: &std::path::Path,
    src_w: u32,
    src_h: u32,
    pixels: &[u8],
    target: RectI32,
    bg_rgb: u32,
) -> Result<deskr_platform::DecodedBitmap, PlatformError> {
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory()?;
    let src_png = dir.join("src.png");
    let out_png = dir.join("out.png");
    encode_png_file(&factory, &src_png, src_w, src_h, pixels)?;
    let spec = PreblurJobSpec {
        wallpaper_path: src_png,
        out_png_path: out_png.clone(),
        monitor_bounds_px: RectI32 {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        target_rect_px: target,
        dpi: 96,
        blur_radius_px: 0,
        position: WallpaperPosition::Tile,
        bg_rgb,
        max_edge_px: 960,
    };
    let codec = WindowsPreblurCodec;
    codec.build_blurred_cache_png(&spec)?;
    codec.decode_cached_png_bgra(&out_png)
}

fn quad_256_pixels() -> Vec<u8> {
    let mut pixels = vec![0u8; 256 * 256 * 4];
    for y in 0..256usize {
        for x in 0..256usize {
            let off = (y * 256 + x) * 4;
            let px = match (x < 128, y < 128) {
                (true, true) => [255, 0, 0, 255],     // Blue
                (false, true) => [0, 255, 0, 255],    // Green
                (true, false) => [0, 0, 255, 255],    // Red
                (false, false) => [0, 255, 255, 255], // Yellow
            };
            pixels[off..off + 4].copy_from_slice(&px);
        }
    }
    pixels
}

#[test]
fn wic_preblur_tile_subrect_and_overhang_preserve_phase_and_bg_mask() {
    let dir1 = make_temp_dir("deskr_wic_subrect").expect("mkdir");
    let sub = build_and_decode_tile(
        &dir1,
        256,
        256,
        &quad_256_pixels(),
        RectI32 {
            x: 128,
            y: 128,
            width: 512,
            height: 512,
        },
        0x112233,
    )
    .expect("decode subrect");
    assert_eq!((sub.width, sub.height), (128, 128));
    let px = |x: usize, y: usize| -> &[u8] {
        let i = (y * 128 + x) * 4;
        &sub.pixels[i..i + 4]
    };
    assert_eq!(px(2, 2), &[0, 255, 255, 255]); // Yellow (128,128)
    assert_eq!(px(48, 2), &[0, 0, 255, 255]); // Red (256,128)
    assert_eq!(px(2, 48), &[0, 255, 0, 255]); // Green (128,256)
    assert_eq!(px(48, 48), &[255, 0, 0, 255]); // Blue (256,256)
    let _ = fs::remove_dir_all(&dir1);

    let dir2 = make_temp_dir("deskr_wic_overhang").expect("mkdir");
    let over = build_and_decode_tile(
        &dir2,
        256,
        256,
        &quad_256_pixels(),
        RectI32 {
            x: -128,
            y: -128,
            width: 512,
            height: 512,
        },
        0x112233,
    )
    .expect("decode overhang");
    assert_eq!((over.width, over.height), (128, 128));
    let opx = |x: usize, y: usize| -> &[u8] {
        let i = (y * 128 + x) * 4;
        &over.pixels[i..i + 4]
    };
    assert_eq!(opx(2, 2), &[0x33, 0x22, 0x11, 255]);
    assert_eq!(opx(2, 40), &[0x33, 0x22, 0x11, 255]);
    assert_eq!(opx(40, 2), &[0x33, 0x22, 0x11, 255]);
    assert_eq!(opx(40, 40), &[255, 0, 0, 255]);
    let _ = fs::remove_dir_all(&dir2);
}

#[test]
fn wic_preblur_tile_seam_crossing_wraps_cleanly_without_middle_bleed() {
    let dir = make_temp_dir("deskr_wic_seam").expect("mkdir");
    let mut pixels = vec![0u8; 1000 * 1000 * 4];
    for y in 0..1000usize {
        for x in 0..1000usize {
            let off = (y * 1000 + x) * 4;
            let px = if x < 200 {
                [0, 255, 0, 255] // Green
            } else if x < 800 {
                [0, 0, 255, 255] // Red
            } else {
                [255, 0, 0, 255] // Blue
            };
            pixels[off..off + 4].copy_from_slice(&px);
        }
    }
    let decoded = build_and_decode_tile(
        &dir,
        1000,
        1000,
        &pixels,
        RectI32 {
            x: 800,
            y: 0,
            width: 400,
            height: 400,
        },
        0x000000,
    )
    .expect("decode seam");
    assert_eq!((decoded.width, decoded.height), (100, 100));
    for y in 0..100usize {
        for x in 0..100usize {
            let i = (y * 100 + x) * 4;
            let expected = if x < 50 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 0, 255]
            };
            assert_eq!(
                &decoded.pixels[i..i + 4],
                &expected,
                "unexpected pixel at ({x},{y})"
            );
        }
    }
    let _ = fs::remove_dir_all(&dir);
}
