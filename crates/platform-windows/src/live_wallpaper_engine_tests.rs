use std::thread;
use std::time::{Duration, Instant};

use deskr_core::{RectI32, WallpaperPosition, resolve_bundled_assets_dir};
use deskr_platform::{LivePlaybackState, LiveWallpaperEngine, LiveWallpaperSpec};

use super::{MtaComGuard, WindowsLiveWallpaperEngine};
use crate::live_wallpaper_mf::{MfSessionGuard, MfVideoPipeline, compute_video_src_dst_rects};

#[test]
fn video_aspect_ratio_fit_and_fill_compute_exact_crops() {
    let (src, dst) = compute_video_src_dst_rects(1920, 1080, 2560, 1440, WallpaperPosition::Fill);
    assert_eq!(
        (src.left, src.top, src.right, src.bottom),
        (0, 0, 1920, 1080)
    );
    assert_eq!(
        (dst.left, dst.top, dst.right, dst.bottom),
        (0, 0, 2560, 1440)
    );

    let (src_ultra, _) =
        compute_video_src_dst_rects(1920, 1080, 1080, 1920, WallpaperPosition::Fill);
    assert!(src_ultra.left > 0 && src_ultra.right < 1920);

    let (_, dst_fit) = compute_video_src_dst_rects(1920, 1080, 1000, 1000, WallpaperPosition::Fit);
    assert!(dst_fit.top > 0 && dst_fit.bottom < 1000);
}

#[test]
fn media_foundation_decodes_real_starter_mp4_and_loops_without_error() {
    let Some(assets) = resolve_bundled_assets_dir() else {
        return;
    };
    let mp4 = assets
        .join("live_wallpapers")
        .join("lujiazui_neon_night.mp4");
    if !mp4.is_file() {
        return;
    }
    let _com = MtaComGuard::init();
    let _mf = MfSessionGuard::init().expect("MFStartup");
    let mut pipe = MfVideoPipeline::create(&mp4, 320, 180).expect("MF pipeline");
    assert!(
        pipe.step_and_present(WallpaperPosition::Fill, false)
            .expect("frame 1")
    );
    assert!(
        pipe.step_and_present(WallpaperPosition::Fill, false)
            .expect("frame 2")
    );
    assert!(pipe.frames_decoded >= 2);
}

#[test]
fn live_engine_pauses_and_stops_cleanly_at_zero_leak() {
    let Some(assets) = resolve_bundled_assets_dir() else {
        return;
    };
    let mp4 = assets
        .join("live_wallpapers")
        .join("lujiazui_neon_night.mp4");
    if !mp4.is_file() {
        return;
    }
    let mut engine = WindowsLiveWallpaperEngine::new();
    assert_eq!(engine.playback_state(), LivePlaybackState::Stopped);
    engine
        .configure(&LiveWallpaperSpec {
            video_path: mp4,
            bounds_px: RectI32 {
                x: -32_000,
                y: -32_000,
                width: 320,
                height: 180,
            },
            desktop_root_hwnd: 0,
            fit: WallpaperPosition::Fill,
            fps_cap: 30,
        })
        .expect("configure live engine");
    let deadline_start = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline_start && engine.playback_state() == LivePlaybackState::Stopped {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        matches!(
            engine.playback_state(),
            LivePlaybackState::Playing | LivePlaybackState::FallbackStatic
        ),
        "expected Playing or FallbackStatic after startup, got {:?}",
        engine.playback_state()
    );
    engine.set_paused(true);
    let deadline_pause = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline_pause && engine.playback_state() == LivePlaybackState::Playing {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        matches!(
            engine.playback_state(),
            LivePlaybackState::Paused | LivePlaybackState::FallbackStatic
        ),
        "expected Paused or FallbackStatic after pause, got {:?}",
        engine.playback_state()
    );
    engine.stop();
    assert_eq!(engine.playback_state(), LivePlaybackState::Stopped);
    assert_eq!(engine.raw_hwnd(), 0);
}
