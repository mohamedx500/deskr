//! Top-level input dispatch, selection, double-click, and context menus for `HostUnboxedState`.
#![cfg(windows)]

use std::collections::BTreeMap;

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{BoxId, BoxPlacement, DesktopDocument, MonitorDescriptor};
use deskr_features::unboxed_grid::stable_identity_key;
use deskr_platform::{HostInputEvent, KeyModifiers, MouseButton};
use deskr_platform_windows::context_menu::show_item_context_menu;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::shell_desktop_view::reacquire_and_open_shell_identity;

use super::gestures::OverlayInputEnv;
use super::{HostUnboxedState, UnboxedInputResult};
use crate::host_unboxed_drag::{UnboxedDragState, UnboxedMarqueeState};

impl HostUnboxedState {
    /// Handles marquee selection, multi-icon drag, drop-into-Box, double-click, and context menus.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn handle_input(
        &mut self,
        ev: &HostInputEvent,
        doc: &mut DesktopDocument,
        cached_placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        boxes_visible: bool,
        manager: &WindowsDesktopManager,
        now_epoch_secs: u64,
    ) -> UnboxedInputResult {
        let env = OverlayInputEnv {
            cached_placements,
            monitors,
            boxes_visible,
        };
        match *ev {
            HostInputEvent::OverlayPointerMoved {
                x_dip,
                y_dip,
                screen_px,
            } => return self.on_pointer_moved(x_dip, y_dip, screen_px, doc, &env),
            HostInputEvent::OverlayPointerLeft => self.on_pointer_left(),
            HostInputEvent::OverlayMouseDown {
                button,
                x_dip,
                y_dip,
                screen_px,
                modifiers,
            } => self.on_mouse_down(button, x_dip, y_dip, screen_px, modifiers),
            HostInputEvent::OverlayMouseUp {
                button: MouseButton::Left,
                x_dip,
                y_dip,
                screen_px,
            } => {
                return self.on_left_mouse_up(
                    x_dip,
                    y_dip,
                    screen_px,
                    doc,
                    &env,
                    manager,
                    now_epoch_secs,
                );
            }
            HostInputEvent::OverlayDoubleClick { x_dip, y_dip } => {
                return self.on_double_click(x_dip, y_dip);
            }
            HostInputEvent::OverlayContextMenu {
                x_dip,
                y_dip,
                screen_x,
                screen_y,
            } => return self.on_context_menu(x_dip, y_dip, screen_x, screen_y, manager),
            _ => {}
        }
        UnboxedInputResult::default()
    }

    fn on_pointer_left(&mut self) {
        if self.drag.is_none() && self.marquee.is_none() && self.hovered_idx.take().is_some() {
            self.dirty = true;
        }
    }

    fn selected_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                self.selected_keys
                    .contains(&stable_identity_key(&e.identity))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn on_mouse_down(
        &mut self,
        button: MouseButton,
        x_dip: f32,
        y_dip: f32,
        screen_px: Option<(i32, i32)>,
        modifiers: KeyModifiers,
    ) {
        self.drag = None;
        self.marquee = None;
        let hit = self.hit_test_dip(x_dip, y_dip);
        if button != MouseButton::Left {
            if let Some(idx) = hit
                && let Some(entry) = self.entries.get(idx)
            {
                let key = stable_identity_key(&entry.identity);
                if !self.selected_keys.contains(&key) {
                    self.selected_keys.clear();
                    self.selected_keys.insert(key);
                    self.dirty = true;
                }
            }
            return;
        }
        let Some(idx) = hit else {
            let base = self.selected_keys.clone();
            if !modifiers.ctrl && !modifiers.shift && !self.selected_keys.is_empty() {
                self.selected_keys.clear();
            }
            self.marquee = Some(UnboxedMarqueeState::pending(
                x_dip,
                y_dip,
                modifiers.ctrl,
                modifiers.shift,
                base,
            ));
            self.dirty = true;
            return;
        };
        self.handle_left_down_on_icon(idx, x_dip, y_dip, screen_px, modifiers);
    }

    fn handle_left_down_on_icon(
        &mut self,
        idx: usize,
        x_dip: f32,
        y_dip: f32,
        screen_px: Option<(i32, i32)>,
        modifiers: KeyModifiers,
    ) {
        let Some(entry) = self.entries.get(idx) else {
            return;
        };
        let key = stable_identity_key(&entry.identity);
        let mut collapse_on_click_up = false;
        if modifiers.ctrl {
            if !self.selected_keys.remove(&key) {
                self.selected_keys.insert(key.clone());
            }
            self.selection_anchor_key = Some(key.clone());
        } else if modifiers.shift {
            self.selected_keys.insert(key.clone());
            self.selection_anchor_key = Some(key.clone());
        } else if self.selected_keys.contains(&key) && self.selected_keys.len() > 1 {
            collapse_on_click_up = true;
        } else {
            self.selected_keys.clear();
            self.selected_keys.insert(key.clone());
            self.selection_anchor_key = Some(key.clone());
        }
        self.dirty = true;
        if self.selected_keys.contains(&key)
            && let Some(&tile_rect) = self.tile_rects_dip.get(idx)
        {
            let grid = self.active_grid(self.work_area_px, self.dpi);
            let sel = self.selected_indices();
            self.drag = Some(UnboxedDragState::pending_multi(
                idx,
                &sel,
                &self.entries,
                &self.tile_rects_px,
                x_dip,
                y_dip,
                screen_px,
                tile_rect,
                &grid,
                collapse_on_click_up,
            ));
        }
    }

    fn on_double_click(&mut self, x_dip: f32, y_dip: f32) -> UnboxedInputResult {
        self.drag = None;
        self.marquee = None;
        if let Some(idx) = self.hit_test_dip(x_dip, y_dip) {
            if let Some(entry) = self.entries.get(idx) {
                let fallback = (!entry.identity.is_virtual()).then_some(entry.path.as_path());
                let _ = reacquire_and_open_shell_identity(&entry.identity, fallback);
            }
            return UnboxedInputResult::default();
        }
        UnboxedInputResult {
            empty_double_click: true,
            ..Default::default()
        }
    }

    fn on_context_menu(
        &mut self,
        x_dip: f32,
        y_dip: f32,
        screen_x: i32,
        screen_y: i32,
        manager: &WindowsDesktopManager,
    ) -> UnboxedInputResult {
        let Some(idx) = self.hit_test_dip(x_dip, y_dip) else {
            if !self.selected_keys.is_empty() {
                self.selected_keys.clear();
                self.dirty = true;
            }
            return UnboxedInputResult {
                empty_context_menu: Some((screen_x, screen_y)),
                ..Default::default()
            };
        };
        if let Some(entry) = self.entries.get(idx) {
            let key = stable_identity_key(&entry.identity);
            if !self.selected_keys.contains(&key) {
                self.selected_keys.clear();
                self.selected_keys.insert(key);
                self.dirty = true;
            }
        }
        let paths: Vec<std::path::PathBuf> = self
            .entries
            .iter()
            .filter(|e| {
                !e.identity.is_virtual()
                    && self
                        .selected_keys
                        .contains(&stable_identity_key(&e.identity))
            })
            .map(|e| e.path.clone())
            .collect();
        if !paths.is_empty()
            && let Some(win) = manager.unboxed_overlay()
        {
            let _ = show_item_context_menu(
                win.raw_hwnd(),
                screen_x,
                screen_y,
                &paths,
                &[],
                PRODUCT_NAME,
            );
        }
        UnboxedInputResult::default()
    }
}
