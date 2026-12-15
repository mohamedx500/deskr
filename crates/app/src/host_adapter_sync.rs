//! Config side-effect synchronization, cursor overlay, focus/D&D snapshots, and window specs.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopBox, DesktopTab, ItemId, ItemRef, MonitorDescriptor,
    RectI32, TabSource, WorkspaceState, dip_to_px, placement_to_screen_px,
};
use deskr_features::icon_cache::IconCacheConfig;
use deskr_platform::{SurfacePresentationMode, TrayHost};
use deskr_platform_windows::cursor_overlay::WindowsCursorOverlay;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_ui_kit::BoxHitMap;

use super::is_headless_test_desktop;
use crate::host_dnd::{BoxDropSnapshot, HostDndCoordinator};
use crate::host_hotkeys::register_configured_hotkeys;
use crate::host_surface::WindowsSurfaceAdapter;

impl WindowsSurfaceAdapter {
    pub(crate) fn sync_config_side_effects(
        &mut self,
        config: &Config,
        boxes_visible: bool,
        has_boxed_desktop: bool,
        has_any_boxes: bool,
    ) {
        self.sync_hotkey_locale_and_visibility(config, boxes_visible);
        self.sync_render_and_icon_prefs(config);
        self.sync_overlay_and_backdrop_flags(config, has_boxed_desktop, has_any_boxes);
    }

    fn sync_hotkey_locale_and_visibility(&mut self, config: &Config, boxes_visible: bool) {
        let mut menu_dirty = false;
        if config.hotkeys != self.last_hotkey_cfg {
            self.last_hotkey_cfg = config.hotkeys.clone();
            if let Some(ref mut hk) = self.hotkeys {
                register_configured_hotkeys(hk, config);
            }
        }
        if config.general.locale != self.last_locale {
            self.last_locale = config.general.locale.clone();
            self.render.refresh_visual_prefs(&self.last_locale);
            if let Some(ref mut tray) = self.tray {
                let _ = tray.set_labels(self.render.catalog.to_tray_labels());
            }
            menu_dirty = true;
        }
        if boxes_visible != self.last_boxes_visible {
            self.last_boxes_visible = boxes_visible;
            if let Some(ref mut tray) = self.tray {
                let _ = tray.set_boxes_visible(boxes_visible);
            }
            menu_dirty = true;
        }
        if menu_dirty && let Some(ref mut sm) = self.shell_menu {
            crate::host_menus_build::refresh_shell_context_menu(
                sm,
                &self.render.catalog,
                boxes_visible,
            );
        }
    }

    fn sync_render_and_icon_prefs(&mut self, config: &Config) {
        if config.performance != self.last_perf_cfg {
            self.last_perf_cfg = config.performance.clone();
            self.render.icons.reconfigure(
                IconCacheConfig {
                    max_entries: config.performance.icon_cache_max_entries,
                    max_bytes: config.performance.icon_cache_max_bytes,
                    max_gpu_entries: config.performance.gpu_bitmap_budget,
                    ..IconCacheConfig::default()
                },
                &mut self.renderer,
            );
        }
        if config.themes.personalization.desktop_icon_style != self.last_icon_style {
            self.last_icon_style = config.themes.personalization.desktop_icon_style.clone();
            self.render.mark_all_dirty();
            self.unboxed.mark_dirty();
        }
        if config.appearance.frosted_glass_enabled != self.render.last_frosted_glass {
            self.render.last_frosted_glass = config.appearance.frosted_glass_enabled;
            self.render.mark_all_dirty();
        }
    }

    fn sync_overlay_and_backdrop_flags(
        &mut self,
        config: &Config,
        has_boxed_desktop: bool,
        has_any_boxes: bool,
    ) {
        let keep_latched = self.native_icons_hidden_by_deskr && has_any_boxes;
        let active_dedup = !is_headless_test_desktop()
            && !self.safe_mode
            && config.general.hide_desktop_icons
            && (has_boxed_desktop || keep_latched);
        self.backdrop_enabled = active_dedup;
        self.unboxed_enabled = active_dedup && config.general.unboxed_icons_stay_visible;
        if !self.backdrop_enabled && !self.native_icons_hidden_by_deskr && self.backdrop.is_some() {
            self.dnd.sync_desktop_targets(&[]);
            self.backdrop = None;
            self.last_backdrop_state = None;
        } else if self.backdrop_enabled && self.backdrop.is_none() && self.last_desktop_root != 0 {
            let mons = self.cached_monitors.clone();
            self.sync_backdrop(self.last_desktop_root, &mons);
            self.sync_desktop_drop_targets();
            self.render.aux_restack_needed = true;
        }
        if !self.unboxed_enabled && !self.native_icons_hidden_by_deskr && self.unboxed.is_active() {
            self.dnd.sync_desktop_targets(&[]);
            self.unboxed.teardown_now(
                &mut self.manager,
                &mut self.renderer,
                self.last_desktop_root,
            );
            self.sync_desktop_drop_targets();
        }
        self.cursor_overlay = sync_cursor_overlay_instance(
            self.cursor_overlay.take(),
            is_headless_test_desktop(),
            self.safe_mode,
            config,
        );
    }

    pub(crate) fn refresh_box_fingerprints(
        &mut self,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
    ) {
        self.cached_box_fingerprints = workspace
            .boxes
            .iter()
            .map(|b| {
                (
                    b.id,
                    box_content_fingerprint(b, &workspace.items, placements.get(&b.id)),
                )
            })
            .collect();
    }

    pub(crate) fn mark_dirty_boxes_from_fingerprints(
        &mut self,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        force_all: bool,
    ) {
        let mut next_fps = BTreeMap::new();
        for dbox in &workspace.boxes {
            let fp = box_content_fingerprint(dbox, &workspace.items, placements.get(&dbox.id));
            if force_all || self.cached_box_fingerprints.get(&dbox.id) != Some(&fp) {
                self.render.mark_box_dirty(dbox.id);
            }
            next_fps.insert(dbox.id, fp);
        }
        self.cached_box_fingerprints = next_fps;
        if force_all {
            self.render.mark_all_dirty();
        }
    }

    pub(crate) fn sync_placements_only_op(
        &mut self,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) {
        if self.cached_monitors != monitors {
            self.render.mark_all_dirty();
        } else {
            for (&box_id, pl) in placements {
                if self.cached_placements.get(&box_id) != Some(pl) {
                    self.render.mark_box_dirty(box_id);
                }
            }
        }
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
    }

    pub(crate) fn ordered_box_ids_focused_top(
        &self,
        ids: impl IntoIterator<Item = BoxId>,
    ) -> Vec<BoxId> {
        let mut order: Vec<BoxId> = ids.into_iter().collect();
        if let Some(focused) = self.render.last_focused_box
            && let Some(pos) = order.iter().position(|&id| id == focused)
        {
            order.remove(pos);
            order.push(focused);
        }
        order
    }

    pub(crate) fn verify_z_order_if_drifted(&self, progman_hwnd: isize) {
        let bd_hwnd = self
            .backdrop
            .as_ref()
            .map(deskr_platform_windows::backdrop_window::DesktopBackdropWindow::raw_hwnd);
        if self.manager.is_desktop_stack_z_order_valid(
            progman_hwnd,
            None,
            Some(self.widgets.desktop_manager()),
            bd_hwnd,
        ) {
            return;
        }
        let order = self.ordered_box_ids_focused_top(self.cached_placements.keys().copied());
        self.restack_with_box_order(&order);
    }
}

pub(super) fn sync_cursor_overlay_instance(
    existing: Option<WindowsCursorOverlay>,
    headless: bool,
    safe_mode: bool,
    config: &Config,
) -> Option<WindowsCursorOverlay> {
    let want = !headless
        && !safe_mode
        && (config.cursors.click_ripple_enabled || config.cursors.spotlight_enabled);
    if !want {
        return None;
    }
    let accent = config.appearance.custom_accent_rgb;
    if let Some(ov) = existing {
        ov.configure(
            config.cursors.click_ripple_enabled,
            config.cursors.spotlight_enabled,
            accent,
        );
        return Some(ov);
    }
    WindowsCursorOverlay::create(
        config.cursors.click_ripple_enabled,
        config.cursors.spotlight_enabled,
        accent,
    )
    .ok()
}

pub(crate) fn sync_focus_and_dnd(
    manager: &WindowsDesktopManager,
    dnd: &HostDndCoordinator,
    dbox: &DesktopBox,
    tab: &DesktopTab,
    dpi: u32,
    item_refs: &[&ItemRef],
    hit_map: &BoxHitMap,
) {
    if let Some(win) = manager.get(dbox.id) {
        let focus_px: Vec<RectI32> = hit_map
            .interactive_focus_rects()
            .into_iter()
            .map(|r| RectI32 {
                x: dip_to_px(r.x, dpi),
                y: dip_to_px(r.y, dpi),
                width: dip_to_px(r.width, dpi),
                height: dip_to_px(r.height, dpi),
            })
            .collect();
        win.set_interactive_focus_rects_px(focus_px);
    }
    let item_paths: BTreeMap<ItemId, PathBuf> = item_refs
        .iter()
        .map(|it| (it.id, PathBuf::from(&it.path)))
        .collect();
    let tab_is_virtual: BTreeMap<deskr_core::TabId, bool> = dbox
        .tabs
        .iter()
        .map(|t| {
            (
                t.id,
                matches!(t.source, TabSource::Manual | TabSource::RuleBased { .. }),
            )
        })
        .collect();
    dnd.update_snapshot(BoxDropSnapshot {
        box_id: dbox.id,
        active_tab: tab.id,
        is_virtual_box: matches!(tab.source, TabSource::Manual | TabSource::RuleBased { .. }),
        tab_is_virtual,
        hit_map: hit_map.clone(),
        item_paths,
    });
}

pub(crate) fn build_window_specs(
    workspace: &WorkspaceState,
    placements: &BTreeMap<BoxId, BoxPlacement>,
    monitors: &[MonitorDescriptor],
) -> Vec<(BoxId, DesktopWindowConfig)> {
    let Some(fallback) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) else {
        return Vec::new();
    };
    let headless = is_headless_test_desktop();
    workspace
        .boxes
        .iter()
        .filter_map(|b| {
            let pl = placements.get(&b.id)?;
            let mon = monitors
                .iter()
                .find(|m| m.stable_id == pl.monitor_id)
                .unwrap_or(fallback);
            let (mut x, mut y, width, height) = placement_to_screen_px(pl, mon);
            if headless {
                x = -32_000;
                y = -32_000;
            }
            Some((
                b.id,
                DesktopWindowConfig {
                    title: format!("deskr_box_{}", b.id.0),
                    x,
                    y,
                    width,
                    height,
                    presentation: SurfacePresentationMode::DirectComposition,
                    corner_radius_px: 12,
                },
            ))
        })
        .collect()
}

/// Computes a fast per-box content + placement fingerprint so unchanged sibling boxes are never
/// redrawn during layout syncs triggered by drops or edits on another box.
pub(crate) fn box_content_fingerprint(
    dbox: &DesktopBox,
    items: &BTreeMap<ItemId, ItemRef>,
    placement: Option<&BoxPlacement>,
) -> u64 {
    let mut h = DefaultHasher::new();
    dbox.id.hash(&mut h);
    dbox.title.hash(&mut h);
    dbox.active_tab.hash(&mut h);
    dbox.title_visibility.hash(&mut h);
    dbox.opacity.to_bits().hash(&mut h);
    dbox.away_opacity.to_bits().hash(&mut h);
    dbox.color_rgb.hash(&mut h);
    dbox.title_font_family.hash(&mut h);
    dbox.title_font_size_dip.map(f32::to_bits).hash(&mut h);
    dbox.auto_rollup.hash(&mut h);
    for tab in &dbox.tabs {
        tab.id.hash(&mut h);
        tab.name.hash(&mut h);
        tab.sort.hash(&mut h);
        tab.view.hash(&mut h);
        tab.item_ids.len().hash(&mut h);
        for id in &tab.item_ids {
            id.hash(&mut h);
            if let Some(it) = items.get(id) {
                it.path.hash(&mut h);
                it.display_name.hash(&mut h);
                it.kind.hash(&mut h);
                it.availability.hash(&mut h);
                it.source.hash(&mut h);
                it.metadata.size_bytes.hash(&mut h);
                it.metadata.modified_epoch_secs.hash(&mut h);
            }
        }
    }
    if let Some(pl) = placement {
        pl.monitor_id.hash(&mut h);
        pl.rect_dip.x.to_bits().hash(&mut h);
        pl.rect_dip.y.to_bits().hash(&mut h);
        pl.rect_dip.width.to_bits().hash(&mut h);
        pl.rect_dip.height.to_bits().hash(&mut h);
        pl.z_order.hash(&mut h);
        pl.frozen.hash(&mut h);
        pl.rolled_up.hash(&mut h);
        pl.visible.hash(&mut h);
        pl.maximized.hash(&mut h);
    }
    h.finish()
}
