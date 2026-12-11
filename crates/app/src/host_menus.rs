//! Shell `IContextMenu` + Deskr popup menus for boxes and empty desktop backdrop.
#![cfg(windows)]

use std::path::PathBuf;

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{BoxId, BoxViewKind, IconSize, ItemId, RectDip, TabSort, TabSource, px_to_dip};
use deskr_features::box_interaction::BoxInteractionAction;
use deskr_platform_windows::context_menu::{
    ContextMenuOutcome, DeskrMenuEntry, show_item_context_menu, show_popup_menu,
};
use deskr_platform_windows::shell_context_menu::open_native_desktop_context_menu;
use deskr_ui_kit::BoxHitTarget;

use crate::host_hotkeys::spawn_control_center_target;
use crate::host_input::{HostInputContext, create_default_box};
use crate::host_input_actions::{active_topology_key, apply_box_action, resolved_box_placement};
use crate::host_menus_build::{
    CMD_AUTO_ROLLUP, CMD_CREATE_BOX, CMD_FREEZE, CMD_ICON_LARGE, CMD_ICON_MEDIUM, CMD_ICON_SMALL,
    CMD_MAXIMIZE, CMD_REFRESH_ICONS, CMD_REMOVE, CMD_RENAME, CMD_RETURN_TO_DESKTOP, CMD_ROLLUP,
    CMD_RULES, CMD_SETTINGS, CMD_SHOW_NAMES, CMD_VIEW_GRID, CMD_VIEW_LIST,
    build_box_menu_entries_with_item, sort_mode_for_cmd,
};

pub(crate) fn handle_box_context_menu(
    box_id: BoxId,
    x_dip: f32,
    y_dip: f32,
    screen_x: i32,
    screen_y: i32,
    hctx: &mut HostInputContext<'_>,
) {
    let Some(win) = hctx.manager.get(box_id) else {
        return;
    };
    let hwnd = win.raw_hwnd();
    let hit = hctx.render.hit_maps.get(&box_id).map(|m| m.hit_test(x_dip, y_dip));
    let clicked_items = match hit {
        Some(BoxHitTarget::ItemTile { item_id, .. }) => {
            collect_selected_or_clicked_items(box_id, item_id, hctx)
        }
        _ => Vec::new(),
    };
    let is_manual = active_tab_is_manual(box_id, hctx);
    let entries = build_box_menu_entries(box_id, is_manual && !clicked_items.is_empty(), hctx);
    let os_reduce = hctx.render.visual_prefs.reduce_animations;
    hctx.render.menu_open_box = Some(box_id);
    hctx.render
        .anim
        .sync_hold_open(box_id, true, std::time::Instant::now(), hctx.motion, os_reduce);
    let cmd = show_box_or_item_menu(hwnd, box_id, hit, &clicked_items, &entries, screen_x, screen_y, hctx);
    hctx.render.menu_open_box = None;
    reconcile_cursor_after_menu(box_id, os_reduce, hctx);
    let Some(id) = cmd else { return; };
    if id == CMD_RETURN_TO_DESKTOP
        && let Some(tab_id) = hctx.doc.state().boxes.iter().find(|b| b.id == box_id).map(|b| b.active_tab)
    {
        crate::host_item_drag::return_items_to_desktop(box_id, tab_id, &clicked_items, None, hctx);
        return;
    }
    dispatch_deskr_menu_cmd(box_id, id, hctx);
}

fn reconcile_cursor_after_menu(box_id: BoxId, os_reduce: bool, hctx: &mut HostInputContext<'_>) {
    let inside = hctx
        .manager
        .get(box_id)
        .is_some_and(deskr_platform_windows::desktop_window::DesktopLayerWindow::is_cursor_inside);
    if inside {
        hctx.render.anim.on_pointer_enter(box_id, hctx.motion, os_reduce);
    } else {
        let hold = crate::host_input_actions::box_holds_open(box_id, hctx);
        let far = crate::host_input_actions::is_cursor_far_from_box(hctx.manager, box_id);
        hctx.render.anim.on_pointer_leave_with_proximity(
            box_id, std::time::Instant::now(), hctx.config.boxes.cursor_away_fade_enabled,
            hctx.config.boxes.cursor_away_delay_ms, hold, far, hctx.motion, os_reduce,
        );
    }
    hctx.render.mark_box_dirty(box_id);
}

#[allow(clippy::too_many_arguments)]
fn show_box_or_item_menu(
    hwnd: isize,
    box_id: BoxId,
    hit: Option<BoxHitTarget>,
    clicked_items: &[ItemId],
    entries: &[DeskrMenuEntry],
    screen_x: i32,
    screen_y: i32,
    hctx: &mut HostInputContext<'_>,
) -> Option<u16> {
    if let Some(BoxHitTarget::ItemTile { item_id, .. }) = hit {
        let paths: Vec<PathBuf> = clicked_items
            .iter()
            .filter_map(|id| hctx.doc.state().items.get(id).map(|i| PathBuf::from(&i.path)))
            .collect();
        match show_item_context_menu(hwnd, screen_x, screen_y, &paths, entries, PRODUCT_NAME) {
            Ok(ContextMenuOutcome::DeskrCommand(id)) => Some(id),
            Ok(ContextMenuOutcome::ShellRenameIntercepted) => {
                if let Some(it) = hctx.doc.state().items.get(&item_id) {
                    hctx.render.interactions.entry(box_id).or_default().begin_rename(item_id, &it.display_name);
                    hctx.render.mark_box_dirty(box_id);
                }
                None
            }
            _ => None,
        }
    } else {
        show_popup_menu(hwnd, screen_x, screen_y, entries).ok().flatten()
    }
}

fn active_tab_is_manual(box_id: BoxId, hctx: &HostInputContext<'_>) -> bool {
    hctx.doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab))
        .is_some_and(|t| matches!(t.source, TabSource::Manual))
}

fn collect_selected_or_clicked_items(
    box_id: BoxId,
    item_id: ItemId,
    hctx: &mut HostInputContext<'_>,
) -> Vec<ItemId> {
    let selected = &hctx.render.interactions.entry(box_id).or_default().selected;
    if selected.contains(&item_id) {
        selected.iter().copied().collect()
    } else {
        vec![item_id]
    }
}

fn build_box_menu_entries(
    box_id: BoxId,
    include_return_to_desktop: bool,
    hctx: &HostInputContext<'_>,
) -> Vec<DeskrMenuEntry> {
    let pl = resolved_box_placement(hctx.doc, hctx.monitors, box_id);
    let dbox = hctx.doc.state().boxes.iter().find(|b| b.id == box_id);
    let tab = dbox.and_then(|b| b.tabs.iter().find(|t| t.id == b.active_tab));
    let auto_rollup = dbox.is_some_and(|b| b.auto_rollup);
    build_box_menu_entries_with_item(
        &hctx.render.catalog.box_menu,
        pl,
        tab,
        include_return_to_desktop,
        auto_rollup,
    )
}

pub(crate) fn dispatch_deskr_menu_cmd(box_id: BoxId, cmd: u16, hctx: &mut HostInputContext<'_>) {
    let tab_id = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .map(|b| b.active_tab);
    if let Some(mode) = sort_mode_for_cmd(cmd) {
        if let Some(tid) = tab_id {
            let _ = hctx.doc.set_tab_sort(
                tid,
                TabSort {
                    mode,
                    descending: false,
                },
            );
        }
    } else {
        dispatch_non_sort_cmd(box_id, tab_id, cmd, hctx);
    }
    hctx.persistence.mark_dirty(hctx.now_mono);
    hctx.render.workspace_changed = true;
    hctx.render.mark_all_dirty();
}

fn dispatch_non_sort_cmd(
    box_id: BoxId,
    tab_id: Option<deskr_core::TabId>,
    cmd: u16,
    hctx: &mut HostInputContext<'_>,
) {
    match cmd {
        CMD_CREATE_BOX => create_default_box(hctx),
        CMD_VIEW_GRID | CMD_VIEW_LIST | CMD_ICON_SMALL | CMD_ICON_MEDIUM | CMD_ICON_LARGE
        | CMD_SHOW_NAMES => update_box_view(tab_id, cmd, hctx),
        CMD_REFRESH_ICONS => hctx.render.icons.refresh_all(hctx.renderer),
        CMD_ROLLUP => apply_box_action(box_id, BoxInteractionAction::ToggleRollup(box_id), hctx),
        CMD_AUTO_ROLLUP => toggle_box_auto_rollup(box_id, hctx),
        CMD_MAXIMIZE => toggle_box_maximize(box_id, hctx),
        CMD_FREEZE => toggle_box_freeze(box_id, hctx),
        CMD_RENAME => start_selected_rename(box_id, hctx),
        CMD_RULES => spawn_control_center_target(Some("boxes"), Some(box_id)),
        CMD_SETTINGS => spawn_control_center_target(Some("settings"), None),
        CMD_REMOVE if hctx.doc.delete_box(box_id, hctx.now_epoch_secs).is_ok() => {
            *hctx.layout_dirty = true;
        }
        _ => {}
    }
}

fn toggle_box_maximize(box_id: BoxId, hctx: &mut HostInputContext<'_>) {
    let topo = active_topology_key(hctx.doc.state(), hctx.monitors);
    let mon_id =
        resolved_box_placement(hctx.doc, hctx.monitors, box_id).map(|p| p.monitor_id.as_str());
    let mon = mon_id
        .and_then(|id| hctx.monitors.iter().find(|m| m.stable_id == id))
        .or_else(|| hctx.monitors.iter().find(|m| m.is_primary))
        .or_else(|| hctx.monitors.first());
    let wa = mon.map_or(RectDip::new(0.0, 0.0, 1920.0, 1032.0), |m| {
        RectDip::new(
            0.0,
            0.0,
            px_to_dip(m.work_area_px.width.max(1), m.dpi),
            px_to_dip(m.work_area_px.height.max(1), m.dpi),
        )
    });
    if hctx
        .doc
        .toggle_box_maximized(topo.as_ref(), box_id, wa)
        .is_ok()
    {
        *hctx.layout_dirty = true;
    }
}

fn toggle_box_auto_rollup(box_id: BoxId, hctx: &mut HostInputContext<'_>) {
    let cur = hctx
        .doc
        .state()
        .boxes
        .iter()
        .find(|b| b.id == box_id)
        .is_some_and(|b| b.auto_rollup);
    let next = !cur;
    if hctx.doc.set_box_auto_rollup(box_id, next).is_ok() {
        if next {
            let topo = active_topology_key(hctx.doc.state(), hctx.monitors);
            let _ = hctx.doc.set_box_rolled_up(topo.as_ref(), box_id, false);
        }
        *hctx.layout_dirty = true;
        hctx.render.workspace_changed = true;
    }
}

fn toggle_box_freeze(box_id: BoxId, hctx: &mut HostInputContext<'_>) {
    let topo = active_topology_key(hctx.doc.state(), hctx.monitors);
    let cur = resolved_box_placement(hctx.doc, hctx.monitors, box_id).is_some_and(|p| p.frozen);
    if hctx.doc.set_box_frozen(topo.as_ref(), box_id, !cur).is_ok() {
        *hctx.layout_dirty = true;
    }
}

fn update_box_view(tab_id: Option<deskr_core::TabId>, cmd: u16, hctx: &mut HostInputContext<'_>) {
    let Some(tid) = tab_id else {
        return;
    };
    let Some(mut view) = hctx
        .doc
        .state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .find(|t| t.id == tid)
        .map(|t| t.view)
    else {
        return;
    };
    match cmd {
        CMD_VIEW_GRID => view.kind = BoxViewKind::Grid,
        CMD_VIEW_LIST => view.kind = BoxViewKind::List,
        CMD_ICON_SMALL => view.icon_size = IconSize::Small,
        CMD_ICON_MEDIUM => view.icon_size = IconSize::Medium,
        CMD_ICON_LARGE => view.icon_size = IconSize::Large,
        CMD_SHOW_NAMES => view.show_names = !view.show_names,
        _ => {}
    }
    let _ = hctx.doc.set_tab_view(tid, view);
}

fn start_selected_rename(box_id: BoxId, hctx: &mut HostInputContext<'_>) {
    if let Some(first) = hctx
        .render
        .interactions
        .get(&box_id)
        .and_then(|s| s.selected.iter().next().copied())
        && let Some(it) = hctx.doc.state().items.get(&first)
    {
        hctx.render
            .interactions
            .entry(box_id)
            .or_default()
            .begin_rename(first, &it.display_name);
    }
}

pub(crate) fn handle_backdrop_menu(screen_x: i32, screen_y: i32) {
    if crate::host_adapter::is_headless_test_desktop() {
        return;
    }
    let _ = open_native_desktop_context_menu(screen_x, screen_y);
}

pub(crate) use crate::host_menus_build::run_desktop_action_ipc;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_dnd::HostDndCoordinator;
    use crate::host_render::HostRenderState;
    use deskr_core::{
        BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, RectI32,
    };
    use deskr_features::persistence::DebouncedPersistence;
    use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
    use deskr_render_d2d::D2dRenderer;
    use std::time::Duration;

    fn test_monitors() -> Vec<MonitorDescriptor> {
        vec![
            MonitorDescriptor {
                stable_id: "MON-1".into(),
                bounds_px: RectI32::new(0, 0, 1920, 1080),
                work_area_px: RectI32::new(0, 0, 1920, 1032),
                dpi: 96,
                is_primary: true,
            },
            MonitorDescriptor {
                stable_id: "MON-2".into(),
                bounds_px: RectI32::new(1920, 0, 2160, 1440),
                work_area_px: RectI32::new(1920, 0, 2160, 1440),
                dpi: 144,
                is_primary: false,
            },
        ]
    }

    #[test]
    fn maximize_freeze_and_view_preserve_state_and_mark_layout_dirty() {
        let mut doc = DesktopDocument::new(4);
        let pl = BoxPlacement {
            monitor_id: "MON-2".into(),
            ..BoxPlacement::default()
        };
        let (box_id, tab_id) = doc.create_box("Work", "Main", pl).expect("create");
        let (mut config, motion) = (Config::default(), MotionConfig::default());
        let (mut persistence, mut boxes_visible, mut layout_dirty) =
            (DebouncedPersistence::default(), true, false);
        let (mut shutdown, mut restore) = (false, false);
        let (monitors, mut cached_placements) = (test_monitors(), std::collections::BTreeMap::new());
        let (manager, mut renderer) = (WindowsDesktopManager::new(None, None), D2dRenderer::default());
        let mut render = HostRenderState::new(&config, std::env::temp_dir(), "Win11".into(), None);
        let (mut unboxed, mut dnd) =
            (crate::host_unboxed::HostUnboxedState::default(), HostDndCoordinator::default());
        let mut hctx = HostInputContext {
            doc: &mut doc, config: &mut config, motion: &motion, persistence: &mut persistence,
            boxes_visible: &mut boxes_visible, layout_dirty: &mut layout_dirty,
            shutdown_requested: &mut shutdown, restore_defaults_requested: &mut restore,
            monitors: &monitors, cached_placements: &mut cached_placements,
            manager: &manager, renderer: &mut renderer, render: &mut render,
            unboxed: &mut unboxed, dnd: &mut dnd, tray: None,
            now_mono: Duration::from_secs(1), now_epoch_secs: 100,
        };

        dispatch_deskr_menu_cmd(box_id, CMD_ICON_LARGE, &mut hctx);
        dispatch_deskr_menu_cmd(box_id, CMD_SHOW_NAMES, &mut hctx);
        dispatch_deskr_menu_cmd(box_id, CMD_VIEW_LIST, &mut hctx);
        let tab = hctx.doc.state().boxes[0].tabs[0].view;
        assert_eq!(tab.kind, BoxViewKind::List);
        assert_eq!(tab.icon_size, IconSize::Large);
        assert!(!tab.show_names);
        assert_eq!(hctx.doc.state().boxes[0].tabs[0].id, tab_id);

        dispatch_deskr_menu_cmd(box_id, CMD_MAXIMIZE, &mut hctx);
        assert!(*hctx.layout_dirty);
        let maxed = &hctx.doc.state().default_layouts[&box_id];
        assert!(maxed.maximized);
        // 2160 px at 144 DPI = 1440 DIP; minus 16 DIP margin = 1424 DIP.
        assert!((maxed.rect_dip.width - 1424.0).abs() < 0.5);

        *hctx.layout_dirty = false;
        dispatch_deskr_menu_cmd(box_id, CMD_FREEZE, &mut hctx);
        assert!(*hctx.layout_dirty);
        assert!(hctx.doc.state().default_layouts[&box_id].frozen);
        dispatch_deskr_menu_cmd(box_id, CMD_AUTO_ROLLUP, &mut hctx);
        assert!(hctx.doc.state().boxes[0].auto_rollup);
        assert!(hctx.render.workspace_changed);
    }
}
