use super::*;

fn rect(x: i32, y: i32, width: i32, height: i32) -> RectI32 {
    RectI32 {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn cache_key_is_deterministic_and_sensitive_to_all_fields() {
    let base = PreblurCacheKeyInput {
        wallpaper_path: "c:/wallpapers/forest.jpg",
        mtime_epoch_secs: 1_700_000_000,
        file_size_bytes: 512_000,
        monitor_bounds_px: rect(0, 0, 1920, 1080),
        target_rect_px: rect(0, 0, 1920, 1080),
        dpi: 96,
        blur_radius_px: 18,
        position: WallpaperPosition::Fill,
        bg_rgb: 0x102030,
    };
    let k1 = compute_preblur_cache_key(&base);
    let k2 = compute_preblur_cache_key(&base);
    assert_eq!(k1.len(), 32);
    assert_eq!(k1, k2);

    let diff_dpi = PreblurCacheKeyInput { dpi: 144, ..base };
    let diff_pos = PreblurCacheKeyInput {
        position: WallpaperPosition::Fit,
        ..base
    };
    let diff_box = PreblurCacheKeyInput {
        target_rect_px: rect(40, 40, 320, 240),
        ..base
    };
    assert_ne!(k1, compute_preblur_cache_key(&diff_dpi));
    assert_ne!(k1, compute_preblur_cache_key(&diff_pos));
    assert_ne!(k1, compute_preblur_cache_key(&diff_box));
}

#[test]
fn fill_and_fit_crop_planning_maps_aspect_and_letterbox_accurately() {
    let mon = rect(0, 0, 1920, 1080);
    // Portrait 1000x2000 image in Fill mode on 1920x1080 -> width fills 1920, height is 3840 -> crops middle 1080px
    let fill_plan = map_box_to_wallpaper_crop(
        1000,
        2000,
        mon,
        mon,
        WallpaperPosition::Fill,
        20,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(fill_plan.canvas_w, 480);
    assert_eq!(fill_plan.canvas_h, 270);
    assert_eq!(fill_plan.src_crop_px.x, 0);
    assert_eq!(fill_plan.src_crop_px.width, 1000);
    assert!(fill_plan.src_crop_px.y > 600 && fill_plan.src_crop_px.y < 800);
    assert_eq!(fill_plan.dest_paste_px, rect(0, 0, 480, 270));

    // Portrait 1000x2000 in Fit mode -> height fits 1080, width is 540 centered -> letterboxed paste rect
    let fit_plan = map_box_to_wallpaper_crop(
        1000,
        2000,
        mon,
        mon,
        WallpaperPosition::Fit,
        20,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(fit_plan.src_crop_px, rect(0, 0, 1000, 2000));
    assert!(fit_plan.dest_paste_px.x > 100);
    assert!(fit_plan.dest_paste_px.width < 200);
}

#[test]
fn blur_premul_bgra8_preserves_solid_color_and_premultiplied_alpha() {
    let mut solid = [0x40, 0x80, 0xC0, 0xFF].repeat(16 * 16);
    let expected = solid.clone();
    blur_premul_bgra8(&mut solid, 16, 16, 4);
    assert_eq!(solid, expected);

    // Checkerboard with alpha must stay premultiplied (b,g,r <= a) and smooth out extremes.
    let mut img = vec![0u8; 32 * 32 * 4];
    for y in 0..32 {
        for x in 0..32 {
            let i = (y * 32 + x) * 4;
            if (x + y) % 2 == 0 {
                img[i..i + 4].copy_from_slice(&[200, 150, 100, 200]);
            } else {
                img[i..i + 4].copy_from_slice(&[20, 20, 20, 100]);
            }
        }
    }
    blur_premul_bgra8(&mut img, 32, 32, 3);
    for px in img.as_chunks::<4>().0 {
        assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
    }
    let center = (16 * 32 + 16) * 4;
    assert!(img[center] > 70 && img[center] < 150);
}

#[test]
fn extreme_blur_radius_clamps_safely_without_overflow_or_hang() {
    let mon = rect(0, 0, 1920, 1080);
    for radius in [500_000_u32, u32::MAX] {
        let plan = map_box_to_wallpaper_crop(
            1920,
            1080,
            mon,
            mon,
            WallpaperPosition::Fill,
            radius,
            MAX_PREBLUR_EDGE_PX,
        );
        assert!(plan.scaled_blur_radius >= 1);
        assert!(plan.scaled_blur_radius <= MAX_PREBLUR_RADIUS_PX);

        let mut buf = [50, 100, 150, 200].repeat(32 * 24);
        blur_premul_bgra8(&mut buf, 32, 24, radius);
        for px in buf.as_chunks::<4>().0 {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3]);
        }
    }
}

#[test]
fn preblur_job_spec_strips_utf8_bom() {
    let spec = PreblurJobSpec {
        wallpaper_path: PathBuf::from("c:/wall.png"),
        out_png_path: PathBuf::from("c:/out.png"),
        monitor_bounds_px: rect(0, 0, 1920, 1080),
        target_rect_px: rect(0, 0, 1920, 1080),
        dpi: 96,
        blur_radius_px: 24,
        position: WallpaperPosition::Fill,
        bg_rgb: 0,
        max_edge_px: MAX_PREBLUR_EDGE_PX,
    };
    let json = format!("\u{FEFF}{}", spec.to_json_string().expect("serialize"));
    let parsed = PreblurJobSpec::from_json_str(&json).expect("parse with BOM");
    assert_eq!(parsed, spec);
}

#[test]
fn tile_crop_planning_clips_oversized_and_repeats_smaller_images_1_to_1() {
    let mon = rect(0, 0, 1920, 1080);

    // 1. Oversized 3840x2160 on 1920x1080 -> 1:1 top-left 1920x1080, no squish or repeat.
    let over = map_box_to_wallpaper_crop(
        3840,
        2160,
        mon,
        mon,
        WallpaperPosition::Tile,
        12,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(over.src_crop_px, rect(0, 0, 1920, 1080));
    assert_eq!(over.canvas_w, 480);
    assert_eq!(over.canvas_h, 270);
    assert_eq!(over.dest_paste_px, rect(0, 0, 480, 270));
    assert!(!over.tile_repeat);

    // 2. Partially oversized 3840x540 on 1920x1080 -> clip X to 1920, repeat Y=540.
    let partial = map_box_to_wallpaper_crop(
        3840,
        540,
        mon,
        mon,
        WallpaperPosition::Tile,
        12,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(partial.src_crop_px, rect(0, 0, 1920, 540));
    assert_eq!(partial.dest_paste_px, rect(0, 0, 480, 270));
    assert_eq!(partial.tile_patch_px, (480, 135));
    assert_eq!(partial.tile_phase_px, (0, 0));
    assert!(partial.tile_repeat);

    // 3. Smaller-than-monitor 256x256 on 1920x1080 -> 64x64 tile repeated across 480x270.
    let small = map_box_to_wallpaper_crop(
        256,
        256,
        mon,
        mon,
        WallpaperPosition::Tile,
        12,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(small.src_crop_px, rect(0, 0, 256, 256));
    assert_eq!(small.dest_paste_px, rect(0, 0, 480, 270));
    assert_eq!(small.tile_patch_px, (64, 64));
    assert_eq!(small.tile_phase_px, (0, 0));
    assert!(small.tile_repeat);
}

#[test]
fn tile_crop_planning_maps_sub_rects_and_overhangs_relative_to_monitor() {
    let mon = rect(0, 0, 1920, 1080);
    let mon2 = rect(-1920, 0, 1920, 1080);
    let sub = map_box_to_wallpaper_crop(
        3840,
        2160,
        mon2,
        rect(-1520, 300, 500, 400),
        WallpaperPosition::Tile,
        12,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(sub.src_crop_px, rect(400, 300, 500, 400));
    assert_eq!(sub.dest_paste_px, rect(0, 0, 125, 100));
    assert!(!sub.tile_repeat);

    let overhang = map_box_to_wallpaper_crop(
        3840,
        2160,
        mon,
        rect(-40, 100, 320, 240),
        WallpaperPosition::Tile,
        12,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(overhang.src_crop_px, rect(0, 100, 280, 240));
    assert_eq!(overhang.dest_paste_px, rect(10, 0, 70, 60));
    assert!(!overhang.tile_repeat);

    let offscreen = map_box_to_wallpaper_crop(
        3840,
        2160,
        mon,
        rect(2000, 0, 320, 240),
        WallpaperPosition::Tile,
        12,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(offscreen.src_crop_px, rect(0, 0, 0, 0));
    assert!(!offscreen.tile_repeat);
}

#[test]
fn tile_crop_planning_preserves_phase_seam_wrap_and_overhang_clip() {
    let mon = rect(0, 0, 1920, 1080);

    // 1. 256x256 repeating sub-rect starting at (128, 128) -> phase (32, 32) on 64x64 tile.
    let subrect = map_box_to_wallpaper_crop(
        256,
        256,
        mon,
        rect(128, 128, 512, 512),
        WallpaperPosition::Tile,
        0,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(subrect.src_crop_px, rect(0, 0, 256, 256));
    assert_eq!(subrect.dest_paste_px, rect(0, 0, 128, 128));
    assert_eq!(subrect.tile_patch_px, (64, 64));
    assert_eq!(subrect.tile_phase_px, (32, 32));
    assert!(subrect.tile_repeat);

    // 2. 1000x1000 tile crossing seam at (800, 0, 400, 400) -> full 1000px X tile, phase_x=200.
    let seam = map_box_to_wallpaper_crop(
        1000,
        1000,
        mon,
        rect(800, 0, 400, 400),
        WallpaperPosition::Tile,
        0,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(seam.src_crop_px, rect(0, 0, 1000, 400));
    assert_eq!(seam.dest_paste_px, rect(0, 0, 100, 100));
    assert_eq!(seam.tile_patch_px, (250, 100));
    assert_eq!(seam.tile_phase_px, (200, 0));
    assert!(seam.tile_repeat);

    // 3. 256x256 overhanging target (-128, -128, 512, 512) -> clipped to (32, 32, 96, 96).
    let overhang = map_box_to_wallpaper_crop(
        256,
        256,
        mon,
        rect(-128, -128, 512, 512),
        WallpaperPosition::Tile,
        0,
        MAX_PREBLUR_EDGE_PX,
    );
    assert_eq!(overhang.src_crop_px, rect(0, 0, 256, 256));
    assert_eq!(overhang.dest_paste_px, rect(32, 32, 96, 96));
    assert_eq!(overhang.tile_patch_px, (64, 64));
    assert_eq!(overhang.tile_phase_px, (0, 0));
    assert!(overhang.tile_repeat);
}

#[test]
fn exact_wallpaper_crop_preserves_full_work_area_resolution_without_downsampling() {
    let mon = rect(0, 0, 1920, 1080);
    let work_area = rect(0, 0, 1920, 1032);
    let plan = map_wallpaper_crop_exact(3840, 2160, mon, work_area, WallpaperPosition::Fill);
    assert_eq!(plan.canvas_w, 1920);
    assert_eq!(plan.canvas_h, 1032);
    assert_eq!(plan.scaled_blur_radius, 0);
    assert_eq!(plan.src_crop_px, rect(0, 0, 3840, 2064));
    assert_eq!(plan.dest_paste_px, rect(0, 0, 1920, 1032));
}
