//! Box-scoped pointer, keyboard, focus, and context-menu event dispatch for `--host`.
#![cfg(windows)]

use std::time::Instant;

use deskr_core::{BoxId, DesktopDocument, ItemId};
use deskr_platform::{HostInputEvent, KeyModifiers, MouseButton, VirtualKey};
use deskr_ui_kit::{BoxHitTarget, LayoutDirection};

use super::HostInputContext;
use crate::host_hotkeys::{estimate_cols, matches_hotkey_chord};
use crate::host_input_actions::{
    apply_box_action, build_drag_context, cursor_monitor_dip, handle_wheel_box,
    reveal_focused_item_in_scroll,
};
use crate::host_menus::handle_box_context_menu;

pub(super) fn handle_box_input(ev: HostInputEvent, hctx: &mut HostInputContext<'_>) {
    let os_reduce = hctx.render.visual_prefs.reduce_animations;
    match ev {
        HostInputEvent::PointerEnteredBox { box_id } => {
            hctx.render
                .anim
                .on_pointer_enter(box_id, hctx.motion, os_reduce);
            hctx.render.mark_box_dirty(box_id);
        }
        HostInputEvent::PointerLeftBox { box_id } => {
            handle_pointer_left_box(box_id, os_reduce, hctx);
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
        HostInputEvent::MouseUpBox {
            box_id,
            button,
            x_dip,
            y_dip,
            screen_px,
            ..
        } => handle_mouse_up_box(box_id, button, x_dip, y_dip, screen_px, hctx),
        other => handle_box_key_and_menu_input(other, hctx),
    }
}

fn handle_pointer_left_box(box_id: BoxId, os_reduce: bool, hctx: &mut HostInputContext<'_>) {
    let hold_open = crate::host_input_actions::box_holds_open(box_id, hctx);
    let far_away = crate::host_input_actions::is_cursor_far_from_box(hctx.manager, box_id);
    hctx.render.anim.on_pointer_leave_with_proximity(
        box_id,
        Instant::now(),
        hctx.config.boxes.cursor_away_fade_enabled,
        hctx.config.boxes.cursor_away_delay_ms,
        hold_open,
        far_away,
        hctx.motion,
        os_reduce,
    );
    hctx.render.mark_box_dirty(box_id);
}

fn handle_mouse_up_box(
    box_id: BoxId,
    button: MouseButton,
    x_dip: f32,
    y_dip: f32,
    screen_px: Option<(i32, i32)>,
    hctx: &mut HostInputContext<'_>,
) {
    if button == MouseButton::Left
        && crate::host_item_drag::finish_box_item_drag(box_id, x_dip, y_dip, screen_px, hctx)
    {
        return;
    }
    let act = hctx
        .render
        .interactions
        .entry(box_id)
        .or_default()
        .on_mouse_up(button);
    apply_box_action(box_id, act, hctx);
}

#[allow(clippy::too_many_arguments)]
fn handle_mouse_down_box(
    box_id: BoxId,
    button: MouseButton,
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
    let clicked_hit = hctx
        .render
        .hit_maps
        .get(&box_id)
        .map(|m| m.hit_test(x_dip, y_dip));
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
        HostInputEvent::ContextMenuBox {
            box_id,
            x_dip,
            y_dip,
            screen_x,
            screen_y,
        } => {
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
    let act = hctx
        .render
        .interactions
        .entry(box_id)
        .or_default()
        .on_key_down(
            box_id,
            effective_key,
            modifiers,
            &ordered,
            &hctx.doc.state().items,
            cols,
            rtl,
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
