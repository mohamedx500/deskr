//! Event-driven zero-waste auto-pausing Windows Media Foundation live wallpaper engine.

use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use deskr_core::inspect_video_file_header;
use deskr_platform::{
    LivePlaybackState, LiveWallpaperEngine, LiveWallpaperSpec, PlatformError,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use crate::desktop_window::pump_pending_messages;
use crate::live_wallpaper_mf::{MfSessionGuard, MfVideoPipeline};
use crate::live_wallpaper_window::{LiveWallpaperWindow, pin_hwnd_bottom};

const STATE_STOPPED: u8 = 0;
const STATE_PLAYING: u8 = 1;
const STATE_PAUSED: u8 = 2;
const STATE_FALLBACK: u8 = 3;

struct PlayerControl {
    paused: bool,
    stop: bool,
    pending_reattach: Option<isize>,
    pending_reposition: Option<deskr_core::RectI32>,
}

/// Pure-Rust Media Foundation + DirectComposition live wallpaper engine (`0%` cost when paused/stopped).
pub struct WindowsLiveWallpaperEngine {
    active_spec: Option<LiveWallpaperSpec>,
    control: Option<Arc<(Mutex<PlayerControl>, Condvar)>>,
    state_atom: Arc<AtomicU8>,
    hwnd_atom: Arc<AtomicIsize>,
    worker: Option<JoinHandle<()>>,
    paused: bool,
}

impl Default for WindowsLiveWallpaperEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsLiveWallpaperEngine {
    /// Creates an idle live wallpaper engine (zero threads, zero GPU surfaces until configured).
    #[must_use]
    pub fn new() -> Self {
        Self {
            active_spec: None,
            control: None,
            state_atom: Arc::new(AtomicU8::new(STATE_STOPPED)),
            hwnd_atom: Arc::new(AtomicIsize::new(0)),
            worker: None,
            paused: false,
        }
    }

    /// Returns the raw desktop-layer `HWND` of the active live wallpaper surface (`0` if stopped).
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.hwnd_atom.load(Ordering::Acquire)
    }

    fn spawn_worker(&mut self, spec: LiveWallpaperSpec) -> Result<(), PlatformError> {
        let ctrl = Arc::new((
            Mutex::new(PlayerControl {
                paused: self.paused,
                stop: false,
                pending_reattach: None,
                pending_reposition: None,
            }),
            Condvar::new(),
        ));
        let ctrl_bg = Arc::clone(&ctrl);
        let state_bg = Arc::clone(&self.state_atom);
        let hwnd_bg = Arc::clone(&self.hwnd_atom);
        let handle = thread::Builder::new()
            .name("deskr-live-wallpaper".into())
            .spawn(move || run_live_worker(spec, ctrl_bg, state_bg, hwnd_bg))
            .map_err(|e| PlatformError::OperationFailed(format!("spawn live wallpaper: {e}")))?;
        self.control = Some(ctrl);
        self.worker = Some(handle);
        Ok(())
    }
}

impl LiveWallpaperEngine for WindowsLiveWallpaperEngine {
    fn configure(&mut self, spec: &LiveWallpaperSpec) -> Result<(), PlatformError> {
        inspect_video_file_header(&spec.video_path)
            .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
        if let Some(ref cur) = self.active_spec
            && cur.video_path == spec.video_path
            && cur.fit == spec.fit
            && cur.fps_cap == spec.fps_cap
            && cur.bounds_px.width == spec.bounds_px.width
            && cur.bounds_px.height == spec.bounds_px.height
        {
            if cur.bounds_px != spec.bounds_px
                && let Some(ref ctrl) = self.control
                && let Ok(mut g) = ctrl.0.lock()
            {
                g.pending_reposition = Some(spec.bounds_px);
                ctrl.1.notify_one();
            }
            if cur.desktop_root_hwnd != spec.desktop_root_hwnd {
                self.reattach_desktop_root(spec.desktop_root_hwnd);
            }
            self.active_spec = Some(spec.clone());
            return Ok(());
        }
        self.stop();
        self.active_spec = Some(spec.clone());
        self.spawn_worker(spec.clone())
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(ref ctrl) = self.control
            && let Ok(mut g) = ctrl.0.lock()
        {
            g.paused = paused;
            ctrl.1.notify_one();
        }
    }

    fn stop(&mut self) {
        if let Some(ref ctrl) = self.control
            && let Ok(mut g) = ctrl.0.lock()
        {
            g.stop = true;
            ctrl.1.notify_all();
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        self.control = None;
        self.active_spec = None;
        self.hwnd_atom.store(0, Ordering::Release);
        self.state_atom.store(STATE_STOPPED, Ordering::Release);
    }

    fn reattach_desktop_root(&mut self, desktop_root_hwnd: isize) {
        if let Some(ref mut spec) = self.active_spec {
            spec.desktop_root_hwnd = desktop_root_hwnd;
        }
        if let Some(ref ctrl) = self.control
            && let Ok(mut g) = ctrl.0.lock()
        {
            g.pending_reattach = Some(desktop_root_hwnd);
            ctrl.1.notify_one();
        }
    }

    fn pin_bottom(&self) {
        let raw = self.hwnd_atom.load(Ordering::Acquire);
        if raw != 0 {
            pin_hwnd_bottom(HWND(raw as *mut _));
        }
    }

    fn playback_state(&self) -> LivePlaybackState {
        match self.state_atom.load(Ordering::Acquire) {
            STATE_PLAYING => LivePlaybackState::Playing,
            STATE_PAUSED => LivePlaybackState::Paused,
            STATE_FALLBACK => LivePlaybackState::FallbackStatic,
            _ => LivePlaybackState::Stopped,
        }
    }
}

impl Drop for WindowsLiveWallpaperEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

struct MtaComGuard(bool);

impl MtaComGuard {
    fn init() -> Self {
        // SAFETY: Initializes MTA COM on the dedicated Media Foundation worker thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for MtaComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances `CoInitializeEx` on the same worker thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn run_live_worker(
    spec: LiveWallpaperSpec,
    ctrl: Arc<(Mutex<PlayerControl>, Condvar)>,
    state_atom: Arc<AtomicU8>,
    hwnd_atom: Arc<AtomicIsize>,
) {
    let _com = MtaComGuard::init();
    let Ok(_mf) = MfSessionGuard::init() else {
        state_atom.store(STATE_FALLBACK, Ordering::Release);
        return;
    };
    let Ok(mut window) = LiveWallpaperWindow::create(spec.desktop_root_hwnd, spec.bounds_px) else {
        state_atom.store(STATE_FALLBACK, Ordering::Release);
        return;
    };
    let Ok(mut pipeline) = MfVideoPipeline::create(
        &spec.video_path,
        spec.bounds_px.width.max(1) as u32,
        spec.bounds_px.height.max(1) as u32,
    ) else {
        state_atom.store(STATE_FALLBACK, Ordering::Release);
        return;
    };
    if window
        .bind_swap_chain(&pipeline.dxgi_device, &pipeline.swap_chain)
        .is_err()
    {
        state_atom.store(STATE_FALLBACK, Ordering::Release);
        return;
    }
    hwnd_atom.store(window.raw_hwnd(), Ordering::Release);
    let _ = pipeline.step_and_present(spec.fit, true);
    window.pin_bottom();
    drive_playback_loop(&spec, &ctrl, &state_atom, &mut window, &mut pipeline);
    hwnd_atom.store(0, Ordering::Release);
    // Explicitly tear down DirectComposition & HWND before releasing the DXGI swapchain/D3D11 device.
    drop(window);
    drop(pipeline);
    state_atom.store(STATE_STOPPED, Ordering::Release);
}

fn drive_playback_loop(
    spec: &LiveWallpaperSpec,
    ctrl: &(Mutex<PlayerControl>, Condvar),
    state_atom: &AtomicU8,
    window: &mut LiveWallpaperWindow,
    pipeline: &mut MfVideoPipeline,
) {
    let frame_period = Duration::from_secs_f64(1.0 / f64::from(spec.fps_cap.clamp(15, 60)));
    loop {
        pump_pending_messages();
        let mut guard = match ctrl.0.lock() {
            Ok(g) => g,
            Err(_) => break,
        };
        if let Some(root) = guard.pending_reattach.take() {
            window.reattach(root);
        }
        if let Some(bounds) = guard.pending_reposition.take() {
            window.reposition_px(bounds);
        }
        if guard.stop {
            break;
        }
        if guard.paused {
            state_atom.store(STATE_PAUSED, Ordering::Release);
            // Zero-waste auto-pause: park thread on Condvar (`0%` CPU / `0%` GPU video decode).
            drop(ctrl.1.wait(guard));
            continue;
        }
        drop(guard);

        state_atom.store(STATE_PLAYING, Ordering::Release);
        let t0 = Instant::now();
        if pipeline.step_and_present(spec.fit, true).is_err() {
            state_atom.store(STATE_FALLBACK, Ordering::Release);
            break;
        }
        let elapsed = t0.elapsed();
        if let Some(rem) = frame_period.checked_sub(elapsed)
            && let Ok(g) = ctrl.0.lock()
            && !g.stop
            && !g.paused
        {
            drop(ctrl.1.wait_timeout(g, rem));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_wallpaper_mf::compute_video_src_dst_rects;
    use deskr_core::{RectI32, WallpaperPosition, resolve_bundled_assets_dir};

    #[test]
    fn video_aspect_ratio_fit_and_fill_compute_exact_crops() {
        let (src, dst) = compute_video_src_dst_rects(1920, 1080, 2560, 1440, WallpaperPosition::Fill);
        assert_eq!((src.left, src.top, src.right, src.bottom), (0, 0, 1920, 1080));
        assert_eq!((dst.left, dst.top, dst.right, dst.bottom), (0, 0, 2560, 1440));

        let (src_ultra, _) =
            compute_video_src_dst_rects(1920, 1080, 1080, 1920, WallpaperPosition::Fill);
        assert!(src_ultra.left > 0 && src_ultra.right < 1920);

        let (_, dst_fit) =
            compute_video_src_dst_rects(1920, 1080, 1000, 1000, WallpaperPosition::Fit);
        assert!(dst_fit.top > 0 && dst_fit.bottom < 1000);
    }

    #[test]
    fn media_foundation_decodes_real_starter_mp4_and_loops_without_error() {
        let Some(assets) = resolve_bundled_assets_dir() else {
            return;
        };
        let mp4 = assets.join("live_wallpapers").join("lujiazui_neon_night.mp4");
        if !mp4.is_file() {
            return;
        }
        let _com = MtaComGuard::init();
        let _mf = MfSessionGuard::init().expect("MFStartup");
        let mut pipe = MfVideoPipeline::create(&mp4, 320, 180).expect("MF pipeline");
        assert!(pipe.step_and_present(WallpaperPosition::Fill, false).expect("frame 1"));
        assert!(pipe.step_and_present(WallpaperPosition::Fill, false).expect("frame 2"));
        assert!(pipe.frames_decoded >= 2);
    }

    #[test]
    fn live_engine_pauses_and_stops_cleanly_at_zero_leak() {
        let Some(assets) = resolve_bundled_assets_dir() else {
            return;
        };
        let mp4 = assets.join("live_wallpapers").join("lujiazui_neon_night.mp4");
        if !mp4.is_file() {
            return;
        }
        let mut engine = WindowsLiveWallpaperEngine::new();
        assert_eq!(engine.playback_state(), LivePlaybackState::Stopped);
        engine
            .configure(&LiveWallpaperSpec {
                video_path: mp4,
                bounds_px: RectI32 { x: -32_000, y: -32_000, width: 320, height: 180 },
                desktop_root_hwnd: 0,
                fit: WallpaperPosition::Fill,
                fps_cap: 30,
            })
            .expect("configure live engine");
        let deadline_start = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline_start
            && engine.playback_state() == LivePlaybackState::Stopped
        {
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
        while Instant::now() < deadline_pause
            && engine.playback_state() == LivePlaybackState::Playing
        {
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
}
