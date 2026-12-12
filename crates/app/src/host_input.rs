//! Dispatches pointer, keyboard, backdrop, hotkey, and tray events on `--host`.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, HotkeyAction, ItemId, MonitorDescriptor,
    MotionConfig, RectDip,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_platform::{HostInputEvent, KeyModifiers, TrayCommand, TrayHost, VirtualKey};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{BoxHitTarget, LayoutDirection};

use crate::host_dnd::HostDndCoordinator;
use crate::host_hotkeys::{estimate_cols, matches_hotkey_chord, spawn_control_center};
use crate::host_input_actions::{
    apply_box_action, build_drag_context, cursor_monitor_dip, handle_wheel_box,
    reveal_focused_item_in_scroll,
};
use crate::host_menus::{handle_backdrop_menu, handle_box_context_menu};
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
            (Some(HostInputEvent::OverlayPointerMoved { .. }), HostInputEvent::OverlayPointerMoved { .. })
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
                let res = hctx.unboxed.handle_input(
                    &ev, hctx.doc, hctx.cached_placements, hctx.monitors,
                    *hctx.boxes_visible, hctx.manager, hctx.now_epoch_secs,
                );
                if res.doc_changed {
                    hctx.persistence.mark_dirty(hctx.now_mono);
                    *hctx.layout_dirty = true;
                    hctx.render.workspace_changed = true;
                    hctx.render.mark_all_dirty();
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
            other => handle_box_input(other, hctx),
        }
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
    if let Some(tray) = hctx.tray.as_deref_mut() { let _ = tray.set_boxes_visible(*hctx.boxes_visible); }
    *hctx.layout_dirty = true;
    hctx.render.mark_all_dirty();
    hctx.unboxed.mark_dirty();
}

pub(crate) fn create_default_box(hctx: &mut HostInputContext<'_>) {
    let count = hctx.doc.state().boxes.len();
    let idx = count as f32;
    let pl = BoxPlacement {
        rect_dip: RectDip { x: 48.0 + idx * 24.0, y: 48.0 + idx * 24.0, width: 320.0, height: 240.0 },
        ..BoxPlacement::default()
    };
    let title = format!("{} {}", hctx.render.catalog.box_ui.new_box_title, count + 1);
    let tab = hctx.render.catalog.box_ui.untitled_tab.clone();
    let default_app = hctx.config.appearance.default_box_appearance();
    if hctx.doc.create_box_with_appearance(&title, &tab, pl, default_app).is_ok() {
        if !*hctx.boxes_visible {
            *hctx.boxes_visible = true;
            if let Some(tray) = hctx.tray.as_deref_mut() {
                let _ = tray.set_boxes_visible(true);
            }
        }
        if !hctx.config.general.hide_desktop_icons && !hctx.config.general.unboxed_icons_stay_visible {
            hctx.config.general.hide_desktop_icons = true;
            hctx.config.general.unboxed_icons_stay_visible = true;
        }
        hctx.persistence.mark_dirty(hctx.now_mono);
        *hctx.layout_dirty = true;
        hctx.render.workspace_changed = true;
        hctx.render.mark_all_dirty();
    }
}

fn handle_box_input(ev: HostInputEvent, hctx: &mut HostInputContext<'_>) {
    let os_reduce = hctx.render.visual_prefs.reduce_animations;
    match ev {
        HostInputEvent::PointerEnteredBox { box_id } => {
            hctx.render
                .anim
                .on_pointer_enter(box_id, hctx.motion, os_reduce);
            hctx.render.mark_box_dirty(box_id);
        }
        HostInputEvent::PointerLeftBox { box_id } => {
            let hold_open = crate::host_input_actions::box_holds_open(box_id, hctx);
            let far_away = crate::host_input_actions::is_cursor_far_from_box(hctx.manager, box_id);
            hctx.render.anim.on_pointer_leave_with_proximity(
                box_id, Instant::now(), hctx.config.boxes.cursor_away_fade_enabled,
                hctx.config.boxes.cursor_away_delay_ms, hold_open, far_away, hctx.motion, os_reduce,
            );
            hctx.render.mark_box_dirty(box_id);
        }
        HostInputEvent::PointerMovedBox {
            box_id,
            x_dip,
            y_dip,
            screen_px,
            ..
        } => handle_pointer_moved(box_id, x_dip, y_dip, screen_px, os_reduce, hctx),
        HostInputEvent::MouseDownBox {
            box_id,
            button,
            x_dip,
            y_dip,
            screen_px,
            modifiers,
        } => handle_mouse_down_box(box_id, button, x_dip, y_dip, screen_px, modifiers, hctx),
        HostInputEvent::MouseUpBox { box_id, button, x_dip, y_dip, screen_px, .. } => {
            if button == deskr_platform::MouseButton::Left
                && crate::host_item_drag::finish_box_item_drag(box_id, x_dip, y_dip, screen_px, hctx)
            {
                return;
            }
            let act = hctx.render.interactions.entry(box_id).or_default().on_mouse_up(button);
            apply_box_action(box_id, act, hctx);
        }
        other => handle_box_key_and_menu_input(other, hctx),
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_mouse_down_box(
    box_id: BoxId,
    button: deskr_platform::MouseButton,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    modifiers: KeyModifiers,
    hctx: &mut HostInputContext<'_>,
) {
    if hctx.render.last_focused_box != Some(box_id) {
        hctx.render.raise_box_request = Some(box_id);
    }
    hctx.render.last_focused_box = Some(box_id);
    let clicked_hit = hctx.render.hit_maps.get(&box_id).map(|m| m.hit_test(x_dip, y_dip));
    let renaming_same_tab = matches!(clicked_hit, Some(BoxHitTarget::TabPill(tid))
        if hctx.render.interactions.get(&box_id).and_then(|i| i.tab_rename.as_ref()).is_some_and(|r| r.tab_id == tid));
    if !renaming_same_tab {
        crate::host_input_actions::commit_pending_tab_rename(box_id, hctx);
    }
    let ordered = ordered_tab_items(hctx.doc, box_id);
    let drag_ctx = build_drag_context(hctx, box_id, x_dip, y_dip, screen_px);
    let Some(hit_map) = hctx.render.hit_maps.get(&box_id) else {
        return;
    };
    let act = hctx
        .render
        .interactions
        .entry(box_id)
        .or_default()
        .on_mouse_down(
            box_id, button, x_dip, y_dip, modifiers, hit_map, &ordered, drag_ctx,
        );
    apply_box_action(box_id, act, hctx);
}

fn handle_pointer_moved(
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    os_reduce: bool,
    hctx: &mut HostInputContext<'_>,
) {
    if hctx
        .render
        .anim
        .on_pointer_move_ensure_inside(box_id, hctx.motion, os_reduce)
    {
        hctx.render.mark_box_dirty(box_id);
    }
    if crate::host_item_drag::step_box_item_drag(box_id, x_dip, y_dip, screen_px, hctx) {
        return;
    }
    let cursor_mon = cursor_monitor_dip(hctx, box_id, x_dip, y_dip, screen_px);
    let is_dragging = hctx
        .render
        .interactions
        .get(&box_id)
        .is_some_and(deskr_features::box_interaction::BoxInteractionState::is_dragging_box);
    let Some(hit_map) = hctx.render.hit_maps.get(&box_id) else {
        return;
    };
    if !is_dragging {
        let hovered = match hit_map.hit_test(x_dip, y_dip) {
            BoxHitTarget::ItemTile { item_id, .. } => Some(item_id),
            _ => None,
        };
        hctx.render
            .anim
            .on_item_hover(box_id, hovered, hctx.motion, os_reduce);
    }
    let act = hctx
        .render
        .interactions
        .entry(box_id)
        .or_default()
        .on_pointer_move(box_id, x_dip, y_dip, Some(cursor_mon), hit_map);
    apply_box_action(box_id, act, hctx);
}

fn handle_box_key_and_menu_input(ev: HostInputEvent, hctx: &mut HostInputContext<'_>) {
    match ev {
        HostInputEvent::DoubleClickBox {
            box_id,
            x_dip,
            y_dip,
        } => {
            let Some(hit_map) = hctx.render.hit_maps.get(&box_id) else {
                return;
            };
            let act = hctx
                .render
                .interactions
                .entry(box_id)
                .or_default()
                .on_double_click(box_id, x_dip, y_dip, hit_map);
            apply_box_action(box_id, act, hctx);
        }
        HostInputEvent::WheelBox { box_id, delta_y } => handle_wheel_box(box_id, delta_y, hctx),
        HostInputEvent::KeyDownBox {
            box_id,
            key,
            modifiers,
        } => handle_box_keydown(box_id, key, modifiers, hctx),
        HostInputEvent::CharBox { box_id, ch } => {
            let act = hctx
                .render
                .interactions
                .entry(box_id)
                .or_default()
                .on_char(ch);
            apply_box_action(box_id, act, hctx);
        }
        HostInputEvent::FocusLostBox { box_id } => {
            crate::host_item_drag::cancel_active_item_drag(hctx);
            crate::host_input_actions::commit_pending_tab_rename(box_id, hctx);
            let inter = hctx.render.interactions.entry(box_id).or_default();
            inter.rename = None;
            inter.filter_focused = false;
            inter.cancel_active_drag();
            hctx.render.mark_box_dirty(box_id);
        }
        HostInputEvent::ContextMenuBox { box_id, x_dip, y_dip, screen_x, screen_y } => {
            handle_box_context_menu(box_id, x_dip, y_dip, screen_x, screen_y, hctx);
        }
        _ => {}
    }
}

pub(crate) fn handle_box_keydown(
    box_id: BoxId,
    key: VirtualKey,
    modifiers: KeyModifiers,
    hctx: &mut HostInputContext<'_>,
) {
    hctx.render.last_focused_box = Some(box_id);
    let effective_key =
        if matches_hotkey_chord(key, modifiers, &hctx.config.hotkeys.quick_filter_focus) {
            VirtualKey::FilterShortcut
        } else {
            key
        };
    let ordered = ordered_tab_items(hctx.doc, box_id);
    let cols = estimate_cols(hctx, box_id);
    let rtl = hctx.render.catalog.direction() == LayoutDirection::Rtl;
    let act = hctx.render.interactions.entry(box_id).or_default().on_key_down(
        box_id, effective_key, modifiers, &ordered, &hctx.doc.state().items, cols, rtl,
    );
    reveal_focused_item_in_scroll(box_id, &ordered, hctx);
    apply_box_action(box_id, act, hctx);
}

fn ordered_tab_items(doc: &DesktopDocument, box_id: BoxId) -> Vec<ItemId> {
    doc.state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .map(|t| t.item_ids.clone())
        .unwrap_or_default()
}
