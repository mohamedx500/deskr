//! Manages live `DesktopLayerWindow` instances across Explorer restarts, DPI, and Virtual Desktops.

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};

use deskr_core::{BoxId, RectI32};
use deskr_platform::{DesktopLifecycleEvent, HostInputEvent, PlatformError};

use crate::desktop_window::{DesktopLayerWindow, DesktopWindowConfig};

/// Ordered desktop-layer Z-order target passed to `SetWindowPos(HWND_BOTTOM)` from top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopZLayerEntry {
    /// Desktop Box surface (highest desktop layer, above Widgets and `UnboxedDesktopOverlay`).
    Box(BoxId),
    /// Desktop Widget surface (strictly above `UnboxedDesktopOverlay`, below Boxes).
    Widget(BoxId),
    /// Transparent unboxed desktop icon overlay (strictly below all Widgets and Boxes).
    UnboxedOverlay,
    /// Invisible empty-desktop backdrop (lowest managed surface, directly above wallpaper).
    Backdrop,
}

/// Computes the exact top-to-bottom `HWND_BOTTOM` pin order guaranteeing:
/// `Wallpaper < Backdrop < UnboxedDesktopOverlay < Widgets < Boxes`.
///
/// Calling `SetWindowPos(hwnd, HWND_BOTTOM)` in this sequence leaves earlier entries above later entries.
#[must_use]
pub fn compute_desktop_z_order_pin_sequence(
    boxes_bottom_to_top: &[BoxId],
    widgets_bottom_to_top: &[BoxId],
    has_unboxed_overlay: bool,
    has_backdrop: bool,
) -> Vec<DesktopZLayerEntry> {
    let mut seq = Vec::with_capacity(
        boxes_bottom_to_top.len() + widgets_bottom_to_top.len() + 2,
    );
    for &id in boxes_bottom_to_top.iter().rev() {
        seq.push(DesktopZLayerEntry::Box(id));
    }
    for &id in widgets_bottom_to_top.iter().rev() {
        seq.push(DesktopZLayerEntry::Widget(id));
    }
    if has_unboxed_overlay {
        seq.push(DesktopZLayerEntry::UnboxedOverlay);
    }
    if has_backdrop {
        seq.push(DesktopZLayerEntry::Backdrop);
    }
    seq
}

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
        self.windows.retain(|id, _| desired.contains_key(id));

        let mut created = Vec::new();
        for (box_id, cfg) in specs {
            if !self.windows.contains_key(box_id) {
                let win = self.create_bound_window(Some(*box_id), desktop_root_hwnd, cfg)?;
                self.windows.insert(*box_id, win);
                created.push(*box_id);
            }
        }
        let order: Vec<BoxId> = specs.iter().map(|(id, _)| *id).collect();
        self.restack_boxes(&order);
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

    /// Restacks managed boxes from bottom to top (`box_order_bottom_to_top.last()` stays topmost),
    /// keeping `unboxed_overlay` below all boxes and all surfaces below normal app windows.
    pub fn restack_boxes(&self, box_order_bottom_to_top: &[BoxId]) {
        self.pin_boxes_only(box_order_bottom_to_top);
        self.pin_unboxed_overlay_bottom();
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
                .is_none_or(|w| !w.is_valid_and_visible());
            if needs_recreate {
                self.windows.remove(box_id);
                let win = self.create_bound_window(Some(*box_id), desktop_root_hwnd, cfg)?;
                self.windows.insert(*box_id, win);
                recreated.push(*box_id);
            } else if let Some(win) = self.windows.get_mut(box_id) {
                win.reattach_to_desktop_root(desktop_root_hwnd)?;
            }
        }
        if let Some(overlay) = self.unboxed_overlay.as_mut() {
            if overlay.is_valid_and_visible() {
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
        let Some(cfg) = cfg else {
            self.unboxed_overlay = None;
            return Ok(None);
        };
        let win = match self.unboxed_overlay.as_ref() {
            Some(existing) if existing.is_valid_and_visible() => {
                existing.reposition_px(cfg.x, cfg.y, cfg.width, cfg.height)?;
                existing.set_passthrough_hit_rects(hit_rects.is_empty(), hit_rects);
                existing
            }
            _ => {
                let created = self.create_bound_window(None, desktop_root_hwnd, cfg)?;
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
    ) -> Result<DesktopLayerWindow, PlatformError> {
        let win = DesktopLayerWindow::create(desktop_root_hwnd, cfg)?;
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
mod tests {
    use super::*;

    #[test]
    fn desktop_z_order_places_overlay_strictly_below_widgets_and_boxes() {
        let seq = compute_desktop_z_order_pin_sequence(
            &[BoxId(1), BoxId(2)],
            &[BoxId(10), BoxId(11)],
            true,
            true,
        );
        // Earlier in pin_bottom sequence => higher in Z-order (closer to viewer).
        assert_eq!(
            seq,
            vec![
                DesktopZLayerEntry::Box(BoxId(2)),
                DesktopZLayerEntry::Box(BoxId(1)),
                DesktopZLayerEntry::Widget(BoxId(11)),
                DesktopZLayerEntry::Widget(BoxId(10)),
                DesktopZLayerEntry::UnboxedOverlay,
                DesktopZLayerEntry::Backdrop,
            ]
        );
    }

    fn z_order_positions(targets: &[isize]) -> BTreeMap<isize, usize> {
        use windows::Win32::UI::WindowsAndMessaging::{GW_HWNDNEXT, GetTopWindow, GetWindow};
        let mut pos = BTreeMap::new();
        let mut idx = 0usize;
        // SAFETY: `GetTopWindow(None)` and `GetWindow(GW_HWNDNEXT)` read desktop Z-order.
        let mut cur = unsafe { GetTopWindow(None) }.ok();
        while let Some(h) = cur {
            let raw = h.0 as isize;
            if targets.contains(&raw) {
                pos.insert(raw, idx);
            }
            idx += 1;
            // SAFETY: Walks next sibling top-level window in Z-order.
            cur = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok().filter(|n| !n.0.is_null());
        }
        pos
    }

    #[test]
    fn live_win32_z_order_keeps_box_above_widget_above_unboxed_overlay() {
        use deskr_platform::SurfacePresentationMode;

        let root = crate::desktop_hierarchy::detect_desktop_hierarchy()
            .map_or(0, |h| h.desktop_root_hwnd);
        let mk_cfg = |title: &str| DesktopWindowConfig {
            title: title.to_owned(), x: -32_000, y: -32_000, width: 120, height: 120,
            presentation: SurfacePresentationMode::LayeredBitmap, corner_radius_px: 0,
        };
        let (mut boxes_mgr, mut widgets_mgr) =
            (WindowsDesktopManager::new(None, None), WindowsDesktopManager::new(None, None));
        boxes_mgr.sync_boxes(root, &[(BoxId(1), mk_cfg("deskr_ztest_box"))]).expect("box");
        let ov_hwnd = boxes_mgr
            .sync_unboxed_overlay(root, Some(&mk_cfg("deskr_ztest_ov")), Vec::new())
            .expect("ov")
            .expect("ov hwnd");
        widgets_mgr.sync_boxes(root, &[(BoxId(2), mk_cfg("deskr_ztest_widget"))]).expect("widget");
        let box_hwnd = boxes_mgr.get(BoxId(1)).expect("box win").raw_hwnd();
        let wid_hwnd = widgets_mgr.get(BoxId(2)).expect("wid win").raw_hwnd();

        boxes_mgr.pin_boxes_only(&[BoxId(1)]);
        widgets_mgr.pin_all_windows_bottom();
        boxes_mgr.pin_unboxed_overlay_bottom();

        let ov_win = boxes_mgr.unboxed_overlay().expect("ov win");
        ov_win.set_visible(true);
        assert!(ov_win.probe_mouse_no_activate());
        ov_win.set_visible(false);
        ov_win.set_visible(true);

        let pos = z_order_positions(&[box_hwnd, wid_hwnd, ov_hwnd]);
        let (z_box, z_wid, z_ov) = (pos[&box_hwnd], pos[&wid_hwnd], pos[&ov_hwnd]);
        assert!(z_box < z_wid, "expected box ({z_box}) above widget ({z_wid})");
        assert!(z_wid < z_ov, "expected widget ({z_wid}) above overlay ({z_ov})");
    }
}
