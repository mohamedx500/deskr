//! Event-driven zero-waste auto-pausing Windows Media Foundation live wallpaper engine.
//!
//! The playback worker thread uses `MsgWaitForMultipleObjectsEx(..., QS_ALLINPUT, MWMO_INPUTAVAILABLE)`
//! instead of `Condvar::wait`, so it maintains `0.0%` idle CPU while paused AND keeps its Win32
//! message queue 100% responsive (preventing cross-thread `Progman`/`DestroyWindow` deadlocks).

use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use deskr_core::inspect_video_file_header;
use deskr_platform::{LivePlaybackState, LiveWallpaperEngine, LiveWallpaperSpec, PlatformError};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::WindowsAndMessaging::{
    MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, QS_ALLINPUT,
};

use crate::desktop_attach::ensure_default_desktop_on_current_thread;
use crate::desktop_window::pump_pending_messages;
use crate::live_wallpaper_mf::{MfSessionGuard, MfVideoPipeline};
use crate::live_wallpaper_window::LiveWallpaperWindow;
use crate::win32_raii::OwnedEvent;

const STATE_STOPPED: u8 = 0;
const STATE_PLAYING: u8 = 1;
const STATE_PAUSED: u8 = 2;
const STATE_FALLBACK: u8 = 3;

struct PlayerControl {
    paused: bool,
    stop: bool,
    pending_reattach: Option<isize>,
    pending_reposition: Option<deskr_core::RectI32>,
    pending_pin: bool,
}

struct WorkerSignal {
    control: Mutex<PlayerControl>,
    wake_event: OwnedEvent,
}

impl WorkerSignal {
    fn notify(&self) {
        let _ = self.wake_event.set();
    }
}

/// Pure-Rust Media Foundation + DirectComposition live wallpaper engine (`0%` cost when paused/stopped).
pub struct WindowsLiveWallpaperEngine {
    active_spec: Option<LiveWallpaperSpec>,
    signal: Option<Arc<WorkerSignal>>,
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
            signal: None,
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
        let wake_event = OwnedEvent::new_manual_reset(false)?;
        let sig = Arc::new(WorkerSignal {
            control: Mutex::new(PlayerControl {
                paused: self.paused,
                stop: false,
                pending_reattach: None,
                pending_reposition: None,
                pending_pin: false,
            }),
            wake_event,
        });
        let sig_bg = Arc::clone(&sig);
        let state_bg = Arc::clone(&self.state_atom);
        let hwnd_bg = Arc::clone(&self.hwnd_atom);
        let handle = thread::Builder::new()
            .name("deskr-live-wallpaper".into())
            .spawn(move || run_live_worker(spec, sig_bg, state_bg, hwnd_bg))
            .map_err(|e| PlatformError::OperationFailed(format!("spawn live wallpaper: {e}")))?;
        self.signal = Some(sig);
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
                && let Some(ref sig) = self.signal
                && let Ok(mut g) = sig.control.lock()
            {
                g.pending_reposition = Some(spec.bounds_px);
                sig.notify();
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
        if let Some(ref sig) = self.signal
            && let Ok(mut g) = sig.control.lock()
        {
            g.paused = paused;
            sig.notify();
        }
    }

    fn stop(&mut self) {
        if let Some(ref sig) = self.signal
            && let Ok(mut g) = sig.control.lock()
        {
            g.stop = true;
            sig.notify();
        }
        if let Some(h) = self.worker.take() {
            // Pump calling thread messages while worker tears down its HWND to prevent any cross-thread stall.
            let deadline = Instant::now() + Duration::from_millis(2000);
            while !h.is_finished() && Instant::now() < deadline {
                pump_pending_messages();
                thread::sleep(Duration::from_millis(5));
            }
            if h.is_finished() {
                let _ = h.join();
            } else {
                tracing::warn!("live wallpaper worker did not exit within 2000ms during stop");
            }
        }
        self.signal = None;
        self.active_spec = None;
        self.hwnd_atom.store(0, Ordering::Release);
        self.state_atom.store(STATE_STOPPED, Ordering::Release);
    }

    fn reattach_desktop_root(&mut self, desktop_root_hwnd: isize) {
        if let Some(ref mut spec) = self.active_spec {
            spec.desktop_root_hwnd = desktop_root_hwnd;
        }
        if let Some(ref sig) = self.signal
            && let Ok(mut g) = sig.control.lock()
        {
            g.pending_reattach = Some(desktop_root_hwnd);
            sig.notify();
        }
    }

    fn pin_bottom(&self) {
        if let Some(ref sig) = self.signal
            && let Ok(mut g) = sig.control.lock()
        {
            g.pending_pin = true;
            sig.notify();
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
    sig: Arc<WorkerSignal>,
    state_atom: Arc<AtomicU8>,
    hwnd_atom: Arc<AtomicIsize>,
) {
    let _desk = ensure_default_desktop_on_current_thread().ok();
    let _com = MtaComGuard::init();
    let _mf = match MfSessionGuard::init() {
        Ok(guard) => guard,
        Err(err) => {
            tracing::warn!(error = %err, "live wallpaper MFStartup failed; falling back to static poster");
            state_atom.store(STATE_FALLBACK, Ordering::Release);
            return;
        }
    };
    let mut window = match LiveWallpaperWindow::create(spec.desktop_root_hwnd, spec.bounds_px) {
        Ok(w) => w,
        Err(err) => {
            tracing::warn!(error = %err, "live wallpaper window creation failed; falling back to static poster");
            state_atom.store(STATE_FALLBACK, Ordering::Release);
            return;
        }
    };
    let mut pipeline = match MfVideoPipeline::create(
        &spec.video_path,
        spec.bounds_px.width.max(1) as u32,
        spec.bounds_px.height.max(1) as u32,
    ) {
        Ok(p) => p,
        Err(err) => {
            tracing::warn!(
                error = %err,
                video = %spec.video_path.display(),
                "live wallpaper MF pipeline init failed; falling back to static poster"
            );
            state_atom.store(STATE_FALLBACK, Ordering::Release);
            return;
        }
    };
    if let Err(err) = window.bind_swap_chain(&pipeline.dxgi_device, &pipeline.swap_chain) {
        tracing::warn!(error = %err, "live wallpaper DirectComposition bind failed; falling back to static poster");
        state_atom.store(STATE_FALLBACK, Ordering::Release);
        return;
    }
    hwnd_atom.store(window.raw_hwnd(), Ordering::Release);
    if let Err(err) = pipeline.step_and_present(spec.fit, true) {
        tracing::warn!(error = %err, "live wallpaper initial frame failed");
    }
    window.pin_behind_icons();
    drive_playback_loop(&spec, &sig, &state_atom, &mut window, &mut pipeline);
    hwnd_atom.store(0, Ordering::Release);
    // Explicitly tear down DirectComposition & HWND before releasing the DXGI swapchain/D3D11 device.
    drop(window);
    pump_pending_messages();
    drop(pipeline);
    state_atom.store(STATE_STOPPED, Ordering::Release);
}

fn wait_pumping_messages(sig: &WorkerSignal, timeout_ms: u32) {
    let handles = [sig.wake_event.raw()];
    // SAFETY: Waits at 0% idle CPU until either `wake_event` is signaled, a Win32 message arrives, or `timeout_ms` elapses.
    let _ = unsafe {
        MsgWaitForMultipleObjectsEx(Some(&handles), timeout_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    };
    pump_pending_messages();
}

fn apply_pending_control(
    sig: &WorkerSignal,
    window: &mut LiveWallpaperWindow,
) -> Option<(bool, bool)> {
    let mut g = sig.control.lock().ok()?;
    let _ = sig.wake_event.reset();
    let (paused, stop, reattach, reposition, pin) = (
        g.paused,
        g.stop,
        g.pending_reattach.take(),
        g.pending_reposition.take(),
        std::mem::replace(&mut g.pending_pin, false),
    );
    drop(g);
    if let Some(root) = reattach {
        window.reattach(root);
    }
    if let Some(bounds) = reposition {
        window.reposition_px(bounds);
    }
    if pin {
        window.pin_behind_icons();
    }
    Some((paused, stop))
}

fn drive_playback_loop(
    spec: &LiveWallpaperSpec,
    sig: &WorkerSignal,
    state_atom: &AtomicU8,
    window: &mut LiveWallpaperWindow,
    pipeline: &mut MfVideoPipeline,
) {
    let frame_period = Duration::from_secs_f64(1.0 / f64::from(spec.fps_cap.clamp(15, 60)));
    let mut was_paused = false;
    let mut frame_ticks: u64 = 0;
    loop {
        pump_pending_messages();
        let Some((paused, stop)) = apply_pending_control(sig, window) else {
            break;
        };
        if stop {
            break;
        }
        if paused {
            was_paused = true;
            state_atom.store(STATE_PAUSED, Ordering::Release);
            // Zero-waste auto-pause with live Win32 message pumping (`0%` CPU / `0%` GPU decode, zero deadlocks).
            wait_pumping_messages(sig, INFINITE);
            continue;
        }
        if was_paused || frame_ticks < 45 || frame_ticks.is_multiple_of(15) {
            was_paused = false;
            window.ensure_above_workerw();
        }
        frame_ticks = frame_ticks.saturating_add(1);

        state_atom.store(STATE_PLAYING, Ordering::Release);
        let t0 = Instant::now();
        if let Err(err) = pipeline.step_and_present(spec.fit, true) {
            tracing::warn!(error = %err, "live wallpaper playback step failed; falling back to static poster");
            state_atom.store(STATE_FALLBACK, Ordering::Release);
            break;
        }
        let elapsed = t0.elapsed();
        if let Some(rem) = frame_period.checked_sub(elapsed) {
            let rem_ms = u32::try_from(rem.as_millis()).unwrap_or(16).max(1);
            wait_pumping_messages(sig, rem_ms);
        }
    }
}

#[cfg(test)]
#[path = "live_wallpaper_engine_tests.rs"]
mod tests;
