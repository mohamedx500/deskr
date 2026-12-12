//! Desktop-layer `WS_POPUP` window owned by `desktop_root_hwnd` (`GWLP_HWNDPARENT`).

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use deskr_core::{BoxId, RectI32};
use deskr_platform::{
    AccessibleSurfaceRole, DesktopLifecycleEvent, HostInputEvent, PlatformError,
    SurfacePresentationMode,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, GWLP_HWNDPARENT, HWND_BOTTOM, IsWindow, IsWindowVisible, MA_NOACTIVATE,
    RegisterWindowMessageW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SendMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_CLOSE,
    WM_DPICHANGED, WM_MOUSEACTIVATE, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::desktop_session::set_excluded_from_peek;
use crate::desktop_surface::{
    ZOrderPlacement, has_desktop_layer_ex_styles_for, inspect_z_order, is_window_cloaked,
    paint_layered_argb_surface, window_rect,
};
pub use crate::desktop_window_state::{DesktopWindowConfig, pump_pending_messages};
use crate::desktop_window_state::{WindowState, layer_wndproc, wait_idle_pumping_messages};
use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Per-pixel-alpha desktop-layer window pinned above `desktop_root_hwnd` and below normal apps.
pub struct DesktopLayerWindow {
    handle: OwnedHwnd,
    state: Rc<WindowState>,
    desktop_root_hwnd: isize,
}

/// Enables `PER_MONITOR_AWARE_V2` DPI awareness for the current process (idempotent).
pub fn enable_per_monitor_dpi_v2() {
    // SAFETY: `SetProcessDpiAwarenessContext` is safe to invoke once before window creation.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

impl DesktopLayerWindow {
    /// Creates and pins a desktop-layer window (`LayeredBitmap` or `DirectComposition`) to `HWND_BOTTOM`.
    pub fn create(
        desktop_root_hwnd: isize,
        cfg: &DesktopWindowConfig,
    ) -> Result<Self, PlatformError> {
        enable_per_monitor_dpi_v2();
        let class_name = format!(
            "DeskrS1Layer_{}_{}",
            std::process::id(),
            CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, layer_wndproc)?;
        // SAFETY: `"TaskbarCreated"` is a static null-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let hwnd = create_layer_hwnd(
            desktop_root_hwnd,
            class.hinstance(),
            class.class_pcwstr(),
            cfg,
        )?;
        let state = Rc::new(WindowState::new(
            taskbar_created_msg,
            cfg.presentation,
            cfg.corner_radius_px,
            &cfg.title,
        ));
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        let _ = set_excluded_from_peek(handle.hwnd(), true);
        if cfg.presentation == SurfacePresentationMode::LayeredBitmap {
            paint_layered_argb_surface(handle.hwnd(), cfg.x, cfg.y, cfg.width, cfg.height)?;
        }
        pin_above_desktop_root(handle.hwnd(), &state)?;
        Ok(Self {
            handle,
            state,
            desktop_root_hwnd,
        })
    }

    /// Attaches a lifecycle event sink (e.g., for `WM_DPICHANGED`) and optional UI wakeup callback.
    pub fn set_lifecycle_sink(
        &self,
        tx: mpsc::Sender<DesktopLifecycleEvent>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        *self.state.lifecycle_tx.borrow_mut() = Some(tx);
        *self.state.wakeup.borrow_mut() = wakeup;
    }

    /// Attaches a pointer/keyboard [`HostInputEvent`] sink for `box_id`.
    pub fn set_input_sink(
        &self,
        box_id: BoxId,
        tx: mpsc::Sender<HostInputEvent>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        self.state.input.box_id.set(Some(box_id));
        self.state.input.is_unboxed_overlay.set(false);
        self.state.input.last_dpi.set(self.current_dpi().max(96));
        *self.state.input.input_tx.borrow_mut() = Some(tx);
        *self.state.input.wakeup.borrow_mut() = wakeup;
    }

    /// Attaches a pointer/context-menu [`HostInputEvent`] sink for the unboxed desktop overlay.
    pub fn set_overlay_input_sink(
        &self,
        tx: mpsc::Sender<HostInputEvent>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) {
        self.state.input.box_id.set(None);
        self.state.input.is_unboxed_overlay.set(true);
        self.state.input.last_dpi.set(self.current_dpi().max(96));
        *self.state.input.input_tx.borrow_mut() = Some(tx);
        *self.state.input.wakeup.borrow_mut() = wakeup;
    }

    /// Sets animated visual bottom in pixels so rolled-up areas pass clicks through (`HTTRANSPARENT`).
    pub fn set_animated_hit_height_px(&self, height_px: Option<i32>) {
        self.state.input.animated_hit_height_px.set(height_px);
    }

    /// Updates local pixel hit rects that permit selective click-to-focus (`MA_ACTIVATE`).
    pub fn set_interactive_focus_rects_px(&self, rects: Vec<RectI32>) {
        *self.state.input.interactive_focus_rects_px.borrow_mut() = rects;
    }

    /// Enables click-through `HTTRANSPARENT` outside `rects` (for unboxed desktop icon overlay).
    pub fn set_passthrough_hit_rects(&self, enabled: bool, rects: Vec<RectI32>) {
        self.state.passthrough_outside_hit_rects.set(enabled);
        *self.state.hit_rects.borrow_mut() = rects;
    }

    /// Updates UI Automation (`IRawElementProviderSimple`) role, name, localized role, and ID.
    pub fn set_accessible_metadata(
        &self,
        role: AccessibleSurfaceRole,
        name: &str,
        localized_role: &str,
        automation_id: &str,
    ) {
        self.state
            .a11y
            .update(role, name, localized_role, automation_id);
    }

    /// Returns the raw `HWND` value as `isize`.
    #[must_use]
    pub fn raw_hwnd(&self) -> isize {
        self.handle.hwnd().0 as isize
    }

    /// Returns the presentation mode configured for this window.
    #[must_use]
    pub fn presentation_mode(&self) -> SurfacePresentationMode {
        self.state.presentation
    }

    /// Returns the current DPI-scaled corner radius in pixels.
    #[must_use]
    pub fn corner_radius_px(&self) -> i32 {
        self.state.corner_radius_px.get()
    }

    /// Returns `true` if the OS reports this window handle as valid (even when intentionally hidden).
    #[must_use]
    pub fn is_valid_window(&self) -> bool {
        // SAFETY: `IsWindow` safely inspects any `HWND`.
        unsafe { IsWindow(Some(self.handle.hwnd())).as_bool() }
    }

    /// Returns `true` if the OS reports this window handle as valid and visible.
    #[must_use]
    pub fn is_valid_and_visible(&self) -> bool {
        let hwnd = self.handle.hwnd();
        // SAFETY: `IsWindow` and `IsWindowVisible` safely inspect any `HWND`.
        unsafe { IsWindow(Some(hwnd)).as_bool() && IsWindowVisible(hwnd).as_bool() }
    }

    /// Checks whether DWM currently cloaks this window.
    pub fn is_cloaked(&self) -> Result<bool, PlatformError> {
        is_window_cloaked(self.handle.hwnd())
    }

    /// Checks taskbar/Alt+Tab exclusion and presentation extended styles.
    #[must_use]
    pub fn is_excluded_from_taskbar_and_alttab(&self) -> bool {
        has_desktop_layer_ex_styles_for(self.handle.hwnd(), self.state.presentation)
    }

    /// Returns current Z-order placement relative to `progman_hwnd`.
    #[must_use]
    pub fn z_order_placement(&self, progman_hwnd: isize) -> ZOrderPlacement {
        inspect_z_order(self.handle.hwnd(), progman_hwnd)
    }

    /// Returns the DPI reported by `GetDpiForWindow`.
    #[must_use]
    pub fn current_dpi(&self) -> u32 {
        // SAFETY: `GetDpiForWindow` returns DPI for a valid `HWND`.
        unsafe { GetDpiForWindow(self.handle.hwnd()) }
    }

    /// Returns `(left, top, right, bottom)` screen bounds.
    pub fn bounds(&self) -> Result<(i32, i32, i32, i32), PlatformError> {
        window_rect(self.handle.hwnd())
    }

    /// Returns the Chebyshev pixel distance of the physical OS cursor outside this window (`0` if inside).
    #[must_use]
    pub fn cursor_distance_outside_px(&self) -> Option<i32> {
        self.bounds().ok().and_then(crate::desktop_window_pointer::cursor_distance_outside_bounds)
    }

    /// Returns `true` if the physical OS cursor is currently inside this window's screen bounds.
    #[must_use]
    pub fn is_cursor_inside(&self) -> bool {
        self.cursor_distance_outside_px() == Some(0)
    }

    /// Repositions and resizes the window in physical pixels while preserving relative Z-order.
    pub fn reposition_px(&self, x: i32, y: i32, width: i32, height: i32) -> Result<(), PlatformError> {
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: `self.handle.hwnd()` is a valid top-level `HWND` owned by this thread.
        unsafe { SetWindowPos(self.handle.hwnd(), None, x, y, width.max(1), height.max(1), flags) }
            .map_err(|e| PlatformError::OperationFailed(format!("reposition_px failed: {e}")))
    }

    /// Moves ONLY the window origin in physical pixels (`SWP_NOSIZE`), avoiding D2D/DWM resize work.
    pub fn move_origin_px(&self, x: i32, y: i32) -> Result<(), PlatformError> {
        let flags = SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: `self.handle.hwnd()` is a valid top-level `HWND` owned by this thread.
        unsafe { SetWindowPos(self.handle.hwnd(), None, x, y, 0, 0, flags) }
            .map_err(|e| PlatformError::OperationFailed(format!("move_origin_px failed: {e}")))
    }

    /// Shows or hides this desktop-layer window strictly at `HWND_BOTTOM`; returns `true` if visibility changed.
    pub fn set_visible(&self, visible: bool) -> bool {
        if self.state.last_visible.get() == Some(visible) {
            return false;
        }
        self.state.last_visible.set(Some(visible));
        if visible {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            self.state.pinning_bottom.set(true);
            // SAFETY: Shows owned desktop-layer `HWND` strictly at `HWND_BOTTOM` without activation.
            let _ = unsafe { SetWindowPos(self.handle.hwnd(), Some(HWND_BOTTOM), 0, 0, 0, 0, flags) };
            self.state.pinning_bottom.set(false);
        } else {
            // SAFETY: Hides owned `HWND` cleanly without activating.
            let _ = unsafe { ShowWindow(self.handle.hwnd(), SW_HIDE) };
        }
        true
    }

    /// Toggles internal `pinning_bottom` bypass flag during atomic `DeferWindowPos` restacking.
    pub(crate) fn set_pinning_bottom(&self, pinning: bool) {
        self.state.pinning_bottom.set(pinning);
    }

    /// Re-attaches ownership (`GWLP_HWNDPARENT`) and `HWND_BOTTOM` to a new `desktop_root_hwnd`.
    pub fn reattach_to_desktop_root(&mut self, new_root_hwnd: isize) -> Result<(), PlatformError> {
        self.desktop_root_hwnd = new_root_hwnd;
        let hwnd = self.handle.hwnd();
        // SAFETY: Updating `GWLP_HWNDPARENT` on a valid top-level `WS_POPUP` sets its owner.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, new_root_hwnd) };
        if self.state.last_visible.get() == Some(false) {
            self.pin_bottom_preserving_visibility()
        } else {
            pin_above_desktop_root(hwnd, &self.state)
        }
    }

    /// Re-pins this window to `HWND_BOTTOM` without changing visibility or geometry.
    pub fn pin_bottom_preserving_visibility(&self) -> Result<(), PlatformError> {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        self.state.pinning_bottom.set(true);
        // SAFETY: Re-pins owned `hwnd` to `HWND_BOTTOM` while `pinning_bottom` permits Z-order placement.
        let res = unsafe { SetWindowPos(self.handle.hwnd(), Some(HWND_BOTTOM), 0, 0, 0, 0, flags) };
        self.state.pinning_bottom.set(false);
        res.map_err(|e| {
            PlatformError::OperationFailed(format!("SetWindowPos(HWND_BOTTOM) restack failed: {e}"))
        })
    }

    /// Posts `WM_DPICHANGED` with `(dpi, rect)` to verify per-monitor DPI response.
    pub fn dispatch_synthetic_dpi_change(
        &self,
        dpi: u16,
        rect: (i32, i32, i32, i32),
    ) -> Result<(), PlatformError> {
        let mut suggested = RECT {
            left: rect.0,
            top: rect.1,
            right: rect.2,
            bottom: rect.3,
        };
        let wparam = WPARAM(((dpi as usize) << 16) | (dpi as usize));
        let lparam = LPARAM((&raw mut suggested) as isize);
        // SAFETY: `suggested` stays valid for the synchronous `SendMessageW(WM_DPICHANGED)` call.
        unsafe {
            SendMessageW(
                self.handle.hwnd(),
                WM_DPICHANGED,
                Some(wparam),
                Some(lparam),
            )
        };
        Ok(())
    }

    /// Sends `WM_MOUSEACTIVATE` and verifies the window returns `MA_NOACTIVATE`.
    #[must_use]
    pub fn probe_mouse_no_activate(&self) -> bool {
        // SAFETY: `SendMessageW(WM_MOUSEACTIVATE)` on own `HWND` synchronously queries activation.
        let res = unsafe { SendMessageW(self.handle.hwnd(), WM_MOUSEACTIVATE, None, None) };
        res.0 == MA_NOACTIVATE as isize
    }

    /// Sends `WM_CLOSE` to close only this desktop-layer window cleanly.
    pub fn request_close(&self) {
        // SAFETY: `SendMessageW(WM_CLOSE)` on own `HWND` synchronously notifies `wndproc`.
        unsafe { SendMessageW(self.handle.hwnd(), WM_CLOSE, None, None) };
    }

    /// Pumps pending Win32 messages event-driven for up to `duration`.
    pub fn pump_messages_for(&self, duration: Duration) {
        let _ = wait_idle_pumping_messages(duration);
    }

    /// Returns `(dpi_changed_count, last_dpi, taskbar_created_count, close_requested)`.
    #[must_use]
    pub fn state_snapshot(&self) -> (u32, u32, u32, bool) {
        (
            self.state.dpi_changed_count.get(),
            self.state.last_dpi.get(),
            self.state.taskbar_created_count.get(),
            self.state.close_requested.get(),
        )
    }
}

fn create_layer_hwnd(
    desktop_root_hwnd: isize,
    hinstance: HINSTANCE,
    class_name: PCWSTR,
    cfg: &DesktopWindowConfig,
) -> Result<HWND, PlatformError> {
    let title_w: Vec<u16> = cfg.title.encode_utf16().chain(std::iter::once(0)).collect();
    let owner = HWND(desktop_root_hwnd as *mut std::ffi::c_void);
    let mode_flag = match cfg.presentation {
        SurfacePresentationMode::LayeredBitmap => WS_EX_LAYERED,
        SurfacePresentationMode::DirectComposition => WS_EX_NOREDIRECTIONBITMAP,
    };
    // SAFETY: `class_name` is registered with `hinstance`; `lpCreateParams` is attached later.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | mode_flag,
            class_name,
            PCWSTR(title_w.as_ptr()),
            WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            cfg.x,
            cfg.y,
            cfg.width,
            cfg.height,
            Some(owner),
            None,
            Some(hinstance),
            None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => Err(PlatformError::OperationFailed(
            "CreateWindowExW for DesktopLayerWindow failed".into(),
        )),
    }
}

fn pin_above_desktop_root(hwnd: HWND, state: &WindowState) -> Result<(), PlatformError> {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    state.pinning_bottom.set(true);
    // SAFETY: `HWND_BOTTOM` pins the owned window immediately above its `desktop_root_hwnd` owner.
    let res = unsafe { SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, flags) };
    state.pinning_bottom.set(false);
    res.map_err(|e| {
        PlatformError::OperationFailed(format!("SetWindowPos(HWND_BOTTOM) failed: {e}"))
    })
}
