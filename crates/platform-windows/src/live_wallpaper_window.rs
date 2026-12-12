//! Click-through behind-icons DirectComposition host window for live video wallpapers.

use deskr_core::RectI32;
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISwapChain1};
use windows::Win32::Graphics::Gdi::{
    InvalidateRect, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GW_HWNDPREV, GWLP_HWNDPARENT, GetWindow, HWND_BOTTOM, HWND_TOP, IsWindow,
    SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetParent, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, UnregisterClassW,
};
use windows::core::PCWSTR;

use crate::live_wallpaper_host::{
    create_live_hwnd, is_workerw_class, register_live_window_class, resolve_live_host_placement,
    to_local_origin,
};

/// Click-through `WS_EX_NOREDIRECTIONBITMAP` live wallpaper surface hosted strictly behind desktop icons.
pub(crate) struct LiveWallpaperWindow {
    hwnd: HWND,
    parent_hwnd: Option<HWND>,
    insert_after: HWND,
    is_child: bool,
    screen_bounds: RectI32,
    class_atom: u16,
    class_w: Vec<u16>,
    hinstance: HINSTANCE,
    dcomp_device: Option<IDCompositionDevice>,
    dcomp_target: Option<IDCompositionTarget>,
    dcomp_visual: Option<IDCompositionVisual>,
}

impl LiveWallpaperWindow {
    /// Creates the click-through live wallpaper surface strictly behind `SHELLDLL_DefView` icons.
    pub(crate) fn create(desktop_root_hwnd: isize, bounds: RectI32) -> Result<Self, PlatformError> {
        let (class_w, hinstance, atom) = register_live_window_class()?;
        let placement = resolve_live_host_placement(desktop_root_hwnd);
        let local_origin = to_local_origin(placement.parent_hwnd, bounds);
        let hwnd = create_live_hwnd(&class_w, hinstance, placement, local_origin, bounds)?;
        Ok(Self {
            hwnd,
            parent_hwnd: placement.parent_hwnd,
            insert_after: placement.insert_after,
            is_child: placement.is_child,
            screen_bounds: bounds,
            class_atom: atom,
            class_w,
            hinstance,
            dcomp_device: None,
            dcomp_target: None,
            dcomp_visual: None,
        })
    }

    pub(crate) fn raw_hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }

    /// Binds `swap_chain` onto this window's DirectComposition visual tree and commits.
    pub(crate) fn bind_swap_chain(
        &mut self,
        dxgi_device: &IDXGIDevice,
        swap_chain: &IDXGISwapChain1,
    ) -> Result<(), PlatformError> {
        let dev: IDCompositionDevice =
            // SAFETY: Creates DirectComposition device bound to active DXGI device.
            unsafe { DCompositionCreateDevice(dxgi_device) }.map_err(|e| {
                PlatformError::OperationFailed(format!("DCompositionCreateDevice: {e}"))
            })?;
        // SAFETY: Creates desktop composition target for our owned `self.hwnd`.
        let target = unsafe { dev.CreateTargetForHwnd(self.hwnd, false) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateTargetForHwnd: {e}")))?;
        // SAFETY: Creates root visual and attaches the DXGI swapchain content.
        let visual = unsafe { dev.CreateVisual() }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateVisual: {e}")))?;
        // SAFETY: `swap_chain` is a live flip-model composition swapchain.
        unsafe { visual.SetContent(swap_chain) }
            .map_err(|e| PlatformError::OperationFailed(format!("Visual::SetContent: {e}")))?;
        // SAFETY: Attaches `visual` as root of `target` and commits synchronously.
        unsafe {
            target
                .SetRoot(&visual)
                .map_err(|e| PlatformError::OperationFailed(format!("Target::SetRoot: {e}")))?;
            dev.Commit()
                .map_err(|e| PlatformError::OperationFailed(format!("DComp::Commit: {e}")))?;
        }
        self.dcomp_device = Some(dev);
        self.dcomp_target = Some(target);
        self.dcomp_visual = Some(visual);
        Ok(())
    }

    pub(crate) fn reposition_px(&mut self, bounds: RectI32) {
        self.screen_bounds = bounds;
        let (local_x, local_y) = to_local_origin(self.parent_hwnd, bounds);
        // SAFETY: Repositions owned live wallpaper window on its creating thread behind desktop icons.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(self.insert_after),
                local_x,
                local_y,
                bounds.width.max(1),
                bounds.height.max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    pub(crate) fn reattach(&mut self, desktop_root_hwnd: isize) {
        let placement = resolve_live_host_placement(desktop_root_hwnd);
        self.parent_hwnd = placement.parent_hwnd;
        self.insert_after = placement.insert_after;
        if placement.is_child {
            self.is_child = true;
            if let Some(parent) = placement.parent_hwnd {
                // SAFETY: Re-parents live wallpaper child under live `Progman` or behind-icons `WorkerW`.
                let _ = unsafe { SetParent(self.hwnd, Some(parent)) };
            }
        } else {
            self.is_child = false;
            // SAFETY: Updates owner for fallback popup window.
            unsafe {
                SetWindowLongPtrW(self.hwnd, GWLP_HWNDPARENT, desktop_root_hwnd);
            }
        }
        let bounds = self.screen_bounds;
        self.reposition_px(bounds);
    }

    /// Re-asserts Z-order strictly behind `SHELLDLL_DefView` (and strictly above native `WorkerW`).
    pub(crate) fn pin_behind_icons(&self) {
        if self.hwnd.0.is_null() {
            return;
        }
        // SAFETY: Called on the worker thread owning `self.hwnd`; keeps surface strictly behind icons.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                Some(self.insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
    }

    /// Re-pins above `WorkerW` if Explorer's asynchronous wallpaper crossfade slid a `WorkerW` above us.
    pub(crate) fn ensure_above_workerw(&self) {
        if !self.is_child
            || self.hwnd.0.is_null()
            || self.insert_after == HWND_TOP
            || self.insert_after == HWND_BOTTOM
        {
            return;
        }
        let mut cur = self.hwnd;
        for _ in 0..6 {
            // SAFETY: Walks preceding siblings inside `Progman` to detect newly spawned crossfade `WorkerW`.
            let Ok(prev) = (unsafe { GetWindow(cur, GW_HWNDPREV) }) else {
                break;
            };
            if prev.0.is_null() || prev == self.insert_after {
                break;
            }
            if is_workerw_class(prev) {
                self.pin_behind_icons();
                return;
            }
            cur = prev;
        }
    }
}

impl Drop for LiveWallpaperWindow {
    fn drop(&mut self) {
        self.dcomp_visual = None;
        self.dcomp_target = None;
        self.dcomp_device = None;
        let parent_to_repaint = self.parent_hwnd;
        if !self.hwnd.0.is_null() {
            // SAFETY: Hides, detaches from shell parent, and destroys owned live wallpaper HWND cleanly.
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                if self.is_child {
                    let _ = SetParent(self.hwnd, None);
                }
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
        if self.class_atom != 0 {
            let _ =
                // SAFETY: Unregisters unique class after destroying its sole window.
                unsafe { UnregisterClassW(PCWSTR(self.class_w.as_ptr()), Some(self.hinstance)) };
            self.class_atom = 0;
        }
        if let Some(parent) = parent_to_repaint
            && !parent.0.is_null()
            // SAFETY: Checks parent shell handle validity before scheduling asynchronous repaint.
            && unsafe { IsWindow(Some(parent)).as_bool() }
        {
            // SAFETY: Asynchronously invalidates `Progman`/`WorkerW` so static wallpaper reappears immediately.
            unsafe {
                let _ = InvalidateRect(Some(parent), None, true);
                let _ = RedrawWindow(
                    Some(parent),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
        }
    }
}
