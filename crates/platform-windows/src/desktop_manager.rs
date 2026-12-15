//! Manages live `DesktopLayerWindow` instances across Explorer restarts, DPI, and Virtual Desktops.

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};

use deskr_core::{BoxId, RectI32};
use deskr_platform::{DesktopLifecycleEvent, HostInputEvent, PlatformError};
use windows::Win32::Foundation::HWND;

use crate::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};
pub use crate::desktop_zorder::{
    DesktopZLayerEntry, compute_desktop_z_order_pin_sequence,
    compute_desktop_z_order_pin_sequence_full,
};
use crate::desktop_zorder::{commit_atomic_bottom_chain, is_desktop_stack_z_order_valid};

/// Owns active box surface windows (and optional unboxed overlay) pinned to `desktop_root_hwnd`.
pub struct WindowsDesktopManager {
    windows: BTreeMap<BoxId, DesktopLayerWindow>,
    unboxed_overlay: Option<DesktopLayerWindow>,
    lifecycle_tx: Option<mpsc::Sender<DesktopLifecycleEvent>>,
    input_tx: Option<mpsc::Sender<HostInputEvent>>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for WindowsDesktopManager {
    fn default() -> Self {
        Self::new(None, None)
    }
}

impl WindowsDesktopManager {
    /// Creates an empty desktop-layer window manager.
    #[must_use]
    pub fn new(
        lifecycle_tx: Option<mpsc::Sender<DesktopLifecycleEvent>>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        Self {
            windows: BTreeMap::new(),
            unboxed_overlay: None,
            lifecycle_tx,
            input_tx: None,
            wakeup,
        }
    }

    /// Attaches an input event sink forwarded to every managed box window and unboxed overlay.
    pub fn set_input_sink(&mut self, tx: mpsc::Sender<HostInputEvent>) {
        for (&box_id, win) in &self.windows {
            win.set_input_sink(box_id, tx.clone(), self.wakeup.clone());
        }
        if let Some(overlay) = &self.unboxed_overlay {
            overlay.set_overlay_input_sink(tx.clone(), self.wakeup.clone());
        }
        self.input_tx = Some(tx);
    }

    /// Returns an immutable reference to a managed box window, if present.
    #[must_use]
    pub fn get(&self, box_id: BoxId) -> Option<&DesktopLayerWindow> {
        self.windows.get(&box_id)
    }

    /// Returns an immutable reference to the unboxed desktop overlay window, if present.
    #[must_use]
    pub fn unboxed_overlay(&self) -> Option<&DesktopLayerWindow> {
        self.unboxed_overlay.as_ref()
    }

    /// Returns all currently managed `(BoxId, raw_hwnd)` pairs.
    #[must_use]
    pub fn hwnd_entries(&self) -> Vec<(BoxId, isize)> {
        self.windows
            .iter()
            .map(|(&id, w)| (id, w.raw_hwnd()))
            .collect()
    }

    /// Ensures windows exist for every `(BoxId, DesktopWindowConfig)` in `specs`, returning
    /// the `BoxId`s of newly created windows that require `D2dRenderer::create_surface`.
    pub fn sync_boxes(
        &mut self,
        desktop_root_hwnd: isize,
        specs: &[(BoxId, DesktopWindowConfig)],
    ) -> Result<Vec<BoxId>, PlatformError> {
        let desired: BTreeMap<BoxId, &DesktopWindowConfig> =
            specs.iter().map(|(id, cfg)| (*id, cfg)).collect();
        let prev_len = self.windows.len();
        self.windows.retain(|id, _| desired.contains_key(id));
        let removed_any = self.windows.len() != prev_len;

        let mut created = Vec::new();
        for (box_id, cfg) in specs {
            if !self.windows.contains_key(box_id) {
                let win = self.create_bound_window(Some(*box_id), desktop_root_hwnd, cfg, true)?;
                self.windows.insert(*box_id, win);
                created.push(*box_id);
            }
        }
        if !created.is_empty() || removed_any {
            let order: Vec<BoxId> = specs.iter().map(|(id, _)| *id).collect();
            self.restack_boxes(&order);
        }
        Ok(created)
    }

    /// Pins ONLY managed box windows from top to bottom without touching `unboxed_overlay`.
    pub fn pin_boxes_only(&self, box_order_bottom_to_top: &[BoxId]) {
        for id in box_order_bottom_to_top.iter().rev() {
            if let Some(win) = self.windows.get(id) {
                let _ = win.pin_bottom_preserving_visibility();
            }
        }
    }

    /// Pins every managed window in this manager to `HWND_BOTTOM` (used for widget layers).
    pub fn pin_all_windows_bottom(&self) {
        for win in self.windows.values().rev() {
            let _ = win.pin_bottom_preserving_visibility();
        }
    }

    /// Pins `unboxed_overlay` strictly to `HWND_BOTTOM` (below all boxes and widgets).
    pub fn pin_unboxed_overlay_bottom(&self) {
        if let Some(overlay) = &self.unboxed_overlay {
            let _ = overlay.pin_bottom_preserving_visibility();
        }
    }

    /// Atomically pins ONLY auxiliary surfaces (`UnboxedOverlay > Backdrop`) strictly to
    /// `HWND_BOTTOM` beneath all Boxes and Widgets without touching any Box `HWND`.
    pub fn pin_auxiliary_below_boxes(&self, backdrop_hwnd: Option<isize>) {
        let mut chain = Vec::with_capacity(2);
        if let Some(ov) = &self.unboxed_overlay {
            chain.push(HWND(ov.raw_hwnd() as *mut _));
        }
        if let Some(bd) = backdrop_hwnd.filter(|&h| h != 0) {
            chain.push(HWND(bd as *mut _));
        }
        if chain.is_empty() {
            return;
        }
        if let Some(ov) = &self.unboxed_overlay {
            ov.set_pinning_bottom(true);
        }
        commit_atomic_bottom_chain(&chain);
        if let Some(ov) = &self.unboxed_overlay {
            ov.set_pinning_bottom(false);
        }
    }

    /// Atomically commits a strict top-to-bottom desktop-layer Z-order stack via `DeferWindowPos`:
    /// `Normal Apps > Boxes > Widgets > UnboxedOverlay > Backdrop` (zero intermediate flashing).
    pub fn restack_desktop_stack_atomic(
        &self,
        box_order_bottom_to_top: &[BoxId],
        widgets: Option<&WindowsDesktopManager>,
        backdrop_hwnd: Option<isize>,
    ) {
        let mut chain: Vec<HWND> = Vec::with_capacity(self.windows.len() + 8);
        for id in box_order_bottom_to_top.iter().rev() {
            if let Some(w) = self.windows.get(id) {
                chain.push(HWND(w.raw_hwnd() as *mut _));
            }
        }
        if let Some(wm) = widgets {
            for w in wm.windows.values().rev() {
                chain.push(HWND(w.raw_hwnd() as *mut _));
            }
        }
        if let Some(ov) = &self.unboxed_overlay {
            chain.push(HWND(ov.raw_hwnd() as *mut _));
        }
        if let Some(bd) = backdrop_hwnd.filter(|&h| h != 0) {
            chain.push(HWND(bd as *mut _));
        }
        if chain.is_empty() {
            return;
        }
        self.set_all_pinning_bottom(true);
        if let Some(wm) = widgets {
            wm.set_all_pinning_bottom(true);
        }
        commit_atomic_bottom_chain(&chain);
        if let Some(wm) = widgets {
            wm.set_all_pinning_bottom(false);
        }
        self.set_all_pinning_bottom(false);
    }

    fn set_all_pinning_bottom(&self, pinning: bool) {
        for w in self.windows.values() {
            w.set_pinning_bottom(pinning);
        }
        if let Some(ov) = &self.unboxed_overlay {
            ov.set_pinning_bottom(pinning);
        }
    }

    /// Restacks managed boxes from bottom to top (`box_order_bottom_to_top.last()` stays topmost),
    /// keeping `unboxed_overlay` below all boxes and all surfaces below normal app windows.
    pub fn restack_boxes(&self, box_order_bottom_to_top: &[BoxId]) {
        self.restack_desktop_stack_atomic(box_order_bottom_to_top, None, None);
    }

    /// Re-attaches surviving windows or recreates destroyed ones after `TaskbarCreated`,
    /// returning `BoxId`s whose `D2dRenderer` surfaces must be destroyed and recreated.
    pub fn reattach_or_recreate_all(
        &mut self,
        desktop_root_hwnd: isize,
        specs: &[(BoxId, DesktopWindowConfig)],
    ) -> Result<Vec<BoxId>, PlatformError> {
        let mut recreated = Vec::new();
        for (box_id, cfg) in specs {
            let needs_recreate = self
                .windows
                .get(box_id)
                .is_none_or(|w| !w.is_valid_window());
            if needs_recreate {
                self.windows.remove(box_id);
                let win = self.create_bound_window(Some(*box_id), desktop_root_hwnd, cfg, true)?;
                self.windows.insert(*box_id, win);
                recreated.push(*box_id);
            } else if let Some(win) = self.windows.get_mut(box_id) {
                win.reattach_to_desktop_root(desktop_root_hwnd)?;
            }
        }
        if let Some(overlay) = self.unboxed_overlay.as_mut() {
            if overlay.is_valid_window() {
                overlay.reattach_to_desktop_root(desktop_root_hwnd)?;
            } else {
                self.unboxed_overlay = None;
            }
        }
        let order: Vec<BoxId> = specs.iter().map(|(id, _)| *id).collect();
        self.restack_boxes(&order);
        Ok(recreated)
    }

    /// Repositions and resizes a specific box window in physical pixels.
    pub fn reposition_px(
        &self,
        box_id: BoxId,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> Result<(), PlatformError> {
        if let Some(win) = self.windows.get(&box_id) {
            win.reposition_px(x, y, w, h)?;
        }
        Ok(())
    }

    /// Moves ONLY a specific box window's origin in physical pixels (`SWP_NOSIZE`).
    pub fn move_origin_px(&self, box_id: BoxId, x: i32, y: i32) -> Result<(), PlatformError> {
        if let Some(win) = self.windows.get(&box_id) {
            win.move_origin_px(x, y)?;
        }
        Ok(())
    }

    /// Shows or hides all managed box windows without activating them.
    pub fn set_all_visible(&self, visible: bool) {
        for win in self.windows.values() {
            win.set_visible(visible);
        }
        if let Some(overlay) = &self.unboxed_overlay {
            overlay.set_visible(visible);
        }
    }

    /// Returns `true` when all visible desktop-layer surfaces satisfy strict Z-order with zero drift.
    #[must_use]
    pub fn is_desktop_stack_z_order_valid(
        &self,
        progman_hwnd: isize,
        required_top_box: Option<BoxId>,
        widgets: Option<&WindowsDesktopManager>,
        backdrop_hwnd: Option<isize>,
    ) -> bool {
        let boxes: Vec<isize> = self.windows.values().map(|w| w.raw_hwnd()).collect();
        let wids: Vec<isize> = widgets
            .map(|wm| wm.windows.values().map(|w| w.raw_hwnd()).collect())
            .unwrap_or_default();
        let req = required_top_box.and_then(|id| self.windows.get(&id).map(|w| w.raw_hwnd()));
        let ov = self.unboxed_overlay.as_ref().map(|w| w.raw_hwnd());
        is_desktop_stack_z_order_valid(progman_hwnd, &boxes, req, &wids, ov, backdrop_hwnd)
    }

    /// Re-verifies Z-order across all managed windows and re-pins any that drifted relative to `progman_hwnd`.
    pub fn verify_z_order_all(&mut self, progman_hwnd: isize) -> Result<(), PlatformError> {
        let drifted = self
            .windows
            .values()
            .any(|w| !w.z_order_placement(progman_hwnd).is_desktop_layer_valid());
        if drifted {
            for win in self.windows.values().rev() {
                win.pin_bottom_preserving_visibility()?;
            }
        }
        if let Some(overlay) = &self.unboxed_overlay
            && (!overlay
                .z_order_placement(progman_hwnd)
                .is_desktop_layer_valid()
                || drifted)
        {
            overlay.pin_bottom_preserving_visibility()?;
        }
        Ok(())
    }

    /// Ensures or removes the click-through unboxed icons overlay surface (`ADR-0008`).
    pub fn sync_unboxed_overlay(
        &mut self,
        desktop_root_hwnd: isize,
        cfg: Option<&DesktopWindowConfig>,
        hit_rects: Vec<RectI32>,
    ) -> Result<Option<isize>, PlatformError> {
        self.sync_unboxed_overlay_with_visibility(desktop_root_hwnd, cfg, hit_rects, true)
    }

    /// Ensures or removes the click-through unboxed icons overlay surface, optionally keeping a
    /// newly created overlay hidden until its first frame is painted.
    pub fn sync_unboxed_overlay_with_visibility(
        &mut self,
        desktop_root_hwnd: isize,
        cfg: Option<&DesktopWindowConfig>,
        hit_rects: Vec<RectI32>,
        initially_visible: bool,
    ) -> Result<Option<isize>, PlatformError> {
        let Some(cfg) = cfg else {
            self.unboxed_overlay = None;
            return Ok(None);
        };
        let win = match self.unboxed_overlay.as_ref() {
            Some(existing) if existing.is_valid_window() => {
                let target = (cfg.x, cfg.y, cfg.x + cfg.width, cfg.y + cfg.height);
                if existing.bounds().ok() != Some(target) {
                    existing.reposition_px(cfg.x, cfg.y, cfg.width, cfg.height)?;
                }
                existing.set_passthrough_hit_rects(hit_rects.is_empty(), hit_rects);
                existing
            }
            _ => {
                let created =
                    self.create_bound_window(None, desktop_root_hwnd, cfg, initially_visible)?;
                created.set_passthrough_hit_rects(hit_rects.is_empty(), hit_rects);
                if let Some(tx) = &self.input_tx {
                    created.set_overlay_input_sink(tx.clone(), self.wakeup.clone());
                }
                self.unboxed_overlay = Some(created);
                self.unboxed_overlay
                    .as_ref()
                    .ok_or_else(|| PlatformError::OperationFailed("overlay missing".into()))?
            }
        };
        Ok(Some(win.raw_hwnd()))
    }

    fn create_bound_window(
        &self,
        box_id: Option<BoxId>,
        desktop_root_hwnd: isize,
        cfg: &DesktopWindowConfig,
        initially_visible: bool,
    ) -> Result<DesktopLayerWindow, PlatformError> {
        let win =
            DesktopLayerWindow::create_with_visibility(desktop_root_hwnd, cfg, initially_visible)?;
        if let Some(tx) = &self.lifecycle_tx {
            win.set_lifecycle_sink(tx.clone(), self.wakeup.clone());
        }
        if let (Some(id), Some(tx)) = (box_id, &self.input_tx) {
            win.set_input_sink(id, tx.clone(), self.wakeup.clone());
        }
        Ok(win)
    }
}

#[cfg(test)]
#[path = "desktop_manager_tests.rs"]
mod tests;
