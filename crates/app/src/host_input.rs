//! Dispatches pointer, keyboard, backdrop, hotkey, and tray events on `--host`.
#![cfg(windows)]

#[path = "host_input_box.rs"]
mod box_input;
#[cfg(test)]
pub(crate) use box_input::handle_box_keydown;

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::Duration;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, HotkeyAction, MonitorDescriptor, MotionConfig,
    RectDip,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_platform::{HostInputEvent, TrayCommand, TrayHost};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;

use crate::host_dnd::HostDndCoordinator;
use crate::host_hotkeys::spawn_control_center;
use crate::host_menus::handle_backdrop_menu;
use crate::host_render::HostRenderState;
use crate::host_unboxed::HostUnboxedState;

pub(crate) struct HostInputContext<'a> {
    pub(crate) doc: &'a mut DesktopDocument,
    pub(crate) config: &'a mut Config,
    pub(crate) motion: &'a MotionConfig,
    pub(crate) persistence: &'a mut DebouncedPersistence,
    pub(crate) boxes_visible: &'a mut bool,
    pub(crate) layout_dirty: &'a mut bool,
    pub(crate) shutdown_requested: &'a mut bool,
    pub(crate) restore_defaults_requested: &'a mut bool,
    pub(crate) monitors: &'a [MonitorDescriptor],
    pub(crate) cached_placements: &'a mut BTreeMap<BoxId, BoxPlacement>,
    pub(crate) manager: &'a WindowsDesktopManager,
    pub(crate) renderer: &'a mut D2dRenderer,
    pub(crate) render: &'a mut HostRenderState,
    pub(crate) unboxed: &'a mut HostUnboxedState,
    pub(crate) dnd: &'a mut HostDndCoordinator,
    pub(crate) tray: Option<&'a mut dyn TrayHost>,
    pub(crate) now_mono: Duration,
    pub(crate) now_epoch_secs: u64,
}

/// Coalesces high-frequency consecutive pointer moves (e.g. 1000Hz mice) to the latest sample per pump.
pub(crate) fn coalesce_host_inputs(raw: Vec<HostInputEvent>) -> Vec<HostInputEvent> {
    let mut out: Vec<HostInputEvent> = Vec::with_capacity(raw.len());
    for ev in raw {
        let same_move = matches!(
            (out.last(), &ev),
            (Some(HostInputEvent::PointerMovedBox { box_id: a, .. }), HostInputEvent::PointerMovedBox { box_id: b, .. }) if a == b
        ) || matches!(
            (out.last(), &ev),
            (
                Some(HostInputEvent::OverlayPointerMoved { .. }),
                HostInputEvent::OverlayPointerMoved { .. }
            )
        );
        if same_move && let Some(last) = out.last_mut() {
            *last = ev;
        } else {
            out.push(ev);
        }
    }
    out
}

pub(crate) fn drain_host_inputs(
    rx: &mpsc::Receiver<HostInputEvent>,
    hctx: &mut HostInputContext<'_>,
) {
    let raw: Vec<HostInputEvent> = rx.try_iter().collect();
    for ev in coalesce_host_inputs(raw) {
        match ev {
            HostInputEvent::TrayCommand(cmd) => handle_tray_command(cmd, hctx),
            HostInputEvent::HotkeyTriggered(action) => handle_hotkey(action, hctx),
            HostInputEvent::BackdropDoubleClick => {
                if hctx.config.boxes.double_click_desktop_toggles {
                    toggle_all_boxes_visible(hctx);
                }
            }
            HostInputEvent::BackdropContextMenu { screen_x, screen_y } => {
                handle_backdrop_menu(screen_x, screen_y);
            }
            HostInputEvent::DesktopRefreshRequested => {
                hctx.render.icons.refresh_all(hctx.renderer);
                *hctx.layout_dirty = true;
                hctx.render.mark_all_dirty();
                hctx.unboxed.mark_dirty();
            }
            ev @ (HostInputEvent::OverlayPointerMoved { .. }
            | HostInputEvent::OverlayPointerLeft
            | HostInputEvent::OverlayMouseDown { .. }
            | HostInputEvent::OverlayMouseUp { .. }
            | HostInputEvent::OverlayDoubleClick { .. }
            | HostInputEvent::OverlayContextMenu { .. }) => {
                handle_overlay_input_event(&ev, hctx);
            }
            other => box_input::handle_box_input(other, hctx),
        }
    }
}

fn handle_overlay_input_event(ev: &HostInputEvent, hctx: &mut HostInputContext<'_>) {
    let res = hctx.unboxed.handle_input(
        ev,
        hctx.doc,
        hctx.cached_placements,
        hctx.monitors,
        *hctx.boxes_visible,
        hctx.manager,
        hctx.now_epoch_secs,
    );
    if let Some((items, paths)) = res.start_ole_drag {
        let _ = hctx.dnd.start_outbound_drag_detailed(
            crate::host_dnd::ActiveInternalDrag::UnboxedItems { items, paths },
        );
        hctx.unboxed.mark_dirty();
        return;
    }
    if res.doc_changed {
        hctx.persistence.mark_dirty(hctx.now_mono);
        *hctx.layout_dirty = true;
        hctx.render.workspace_changed = true;
        if let Some(bid) = res.dirty_box {
            hctx.render.mark_box_dirty(bid);
        } else {
            hctx.render.mark_all_dirty();
        }
        hctx.unboxed.mark_dirty();
    } else if res.positions_changed {
        hctx.persistence.mark_dirty(hctx.now_mono);
    }
    if res.empty_double_click && hctx.config.boxes.double_click_desktop_toggles {
        toggle_all_boxes_visible(hctx);
    }
    if let Some((sx, sy)) = res.empty_context_menu {
        handle_backdrop_menu(sx, sy);
    }
}

pub(crate) fn handle_tray_command(cmd: TrayCommand, hctx: &mut HostInputContext<'_>) {
    match cmd {
        TrayCommand::OpenControlCenter => spawn_control_center(),
        TrayCommand::ToggleBoxesVisible => toggle_all_boxes_visible(hctx),
        TrayCommand::RestoreDefaults => *hctx.restore_defaults_requested = true,
        TrayCommand::ExitCleanly => *hctx.shutdown_requested = true,
    }
}

fn handle_hotkey(action: HotkeyAction, hctx: &mut HostInputContext<'_>) {
    match action {
        HotkeyAction::ToggleBoxes => toggle_all_boxes_visible(hctx),
        HotkeyAction::OpenControlCenter => spawn_control_center(),
        HotkeyAction::QuickFilterFocus => {
            let target_id = hctx
                .render
                .last_focused_box
                .filter(|id| hctx.doc.state().boxes.iter().any(|b| b.id == *id))
                .or_else(|| hctx.doc.state().boxes.first().map(|b| b.id));
            if let Some(id) = target_id {
                hctx.render
                    .interactions
                    .entry(id)
                    .or_default()
                    .focus_filter();
                hctx.render.mark_box_dirty(id);
            }
        }
        HotkeyAction::QuickCreateBox => create_default_box(hctx),
        HotkeyAction::OpenStartMenu => {}
    }
}

pub(crate) fn toggle_all_boxes_visible(hctx: &mut HostInputContext<'_>) {
    *hctx.boxes_visible = !*hctx.boxes_visible;
    if let Some(tray) = hctx.tray.as_deref_mut() {
        let _ = tray.set_boxes_visible(*hctx.boxes_visible);
    }
    *hctx.layout_dirty = true;
    hctx.render.mark_all_dirty();
    hctx.unboxed.mark_dirty();
}

pub(crate) fn create_default_box(hctx: &mut HostInputContext<'_>) {
    let count = hctx.doc.state().boxes.len();
    let idx = count as f32;
    let pl = BoxPlacement {
        rect_dip: RectDip {
            x: 48.0 + idx * 24.0,
            y: 48.0 + idx * 24.0,
            width: 320.0,
            height: 240.0,
        },
        ..BoxPlacement::default()
    };
    let title = format!("{} {}", hctx.render.catalog.box_ui.new_box_title, count + 1);
    let tab = hctx.render.catalog.box_ui.untitled_tab.clone();
    let default_app = hctx.config.appearance.default_box_appearance();
    if let Ok((new_box_id, _)) = hctx
        .doc
        .create_box_with_appearance(&title, &tab, pl, default_app)
    {
        let was_visible = *hctx.boxes_visible;
        if !*hctx.boxes_visible {
            *hctx.boxes_visible = true;
            if let Some(tray) = hctx.tray.as_deref_mut() {
                let _ = tray.set_boxes_visible(true);
            }
        }
        hctx.persistence.mark_dirty(hctx.now_mono);
        *hctx.layout_dirty = true;
        hctx.render.workspace_changed = true;
        if was_visible {
            hctx.render.mark_box_dirty(new_box_id);
        } else {
            hctx.render.mark_all_dirty();
        }
    }
}
