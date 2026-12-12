//! Adapter construction, focus/D&D snapshot syncing, and unboxed desktop overlay helpers.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc;

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopBox, DesktopTab, ItemId, ItemRef, MonitorDescriptor,
    RectI32, TabSource, WorkspaceState, dip_to_px, placement_to_screen_px,
};
use deskr_features::icon_cache::IconCacheConfig;
use deskr_host::HostRuntimeContext;
use deskr_platform::{
    DesktopLifecycleEvent, DirectoryScanner, LiveWallpaperEngine, SurfacePresentationMode, TrayHost,
};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::backdrop_window::DesktopBackdropWindow;
use deskr_platform_windows::cursor_overlay::WindowsCursorOverlay;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_session::HostWakeupSignal;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_platform_windows::filesystem::WindowsFilesystem;
use deskr_platform_windows::hotkeys::WindowsHotkeyHost;
use deskr_platform_windows::live_wallpaper_engine::WindowsLiveWallpaperEngine;
use deskr_platform_windows::tray_icon::WindowsTrayIcon;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{BoxHitMap, NativeSurfaceHandle, RendererBackend, SurfaceConfig};

use crate::host_dnd::{BoxDropSnapshot, HostDndCoordinator};
use crate::host_hotkeys::register_configured_hotkeys;
use crate::host_render::HostRenderState;
use crate::host_surface::WindowsSurfaceAdapter;
use crate::host_unboxed::HostUnboxedState;
use crate::host_widgets::HostWidgetSurfaces;

pub(crate) fn is_headless_test_desktop() -> bool {
    std::env::var("DESKR_TEST_HEADLESS_DESKTOP").as_deref() == Ok("1")
}

pub(crate) fn create_windows_adapter(
    ctx: &HostRuntimeContext,
    initial_shell_items: &[deskr_core::JournaledDesktopItem],
    window_events_tx: mpsc::Sender<DesktopLifecycleEvent>,
    wakeup: &HostWakeupSignal,
) -> WindowsSurfaceAdapter {
    let headless = is_headless_test_desktop();
    let (input_tx, input_rx) = mpsc::channel();
    let wake = Some(wakeup.notifier());
    let render = HostRenderState::new(&ctx.config, ctx.paths.preblur_cache_dir.clone(), ctx.os_build.clone(), wake.clone());
    let mut manager = WindowsDesktopManager::new(Some(window_events_tx.clone()), wake.clone());
    manager.set_input_sink(input_tx.clone());
    let widgets = HostWidgetSurfaces::new(Some(window_events_tx), wake.clone());
    let (tray, hotkeys) = create_tray_and_hotkeys(headless, &input_tx, wake, &render, &ctx.config);
    let shell_menu = crate::host_menus_build::create_shell_context_menu(headless || ctx.safe_mode, &render.catalog, true);
    let unboxed_enabled = !headless && ctx.config.general.hide_desktop_icons && ctx.config.general.unboxed_icons_stay_visible && !ctx.safe_mode;
    let backdrop_enabled = !headless && ctx.config.general.hide_desktop_icons && !ctx.safe_mode;
    let cursor_overlay = sync_cursor_overlay_instance(None, headless, ctx.safe_mode, &ctx.config);
    let saved_unboxed = ctx.store.as_ref().and_then(|s| s.load_unboxed_positions().ok()).unwrap_or_default();
    let mut dnd = HostDndCoordinator::default();
    dnd.set_wakeup(Some(wakeup.notifier()));
    WindowsSurfaceAdapter {
        host: WindowsDesktopHost,
        manager,
        renderer: D2dRenderer::default(),
        surface_ids: BTreeMap::new(),
        hwnd_to_box: BTreeMap::new(),
        safe_mode: ctx.safe_mode,
        unboxed_enabled,
        backdrop_enabled,
        desktop_folders: WindowsFilesystem.desktop_folders().ok(),
        unboxed: HostUnboxedState::with_initial_state(saved_unboxed, initial_shell_items.to_vec()),
        render,
        dnd,
        input_tx,
        input_rx,
        wakeup: Some(wakeup.notifier()),
        backdrop: None,
        live_wallpaper: WindowsLiveWallpaperEngine::new(),
        cursor_overlay,
        tray,
        shell_menu,
        hotkeys,
        last_boxes_visible: true,
        last_desktop_root: 0,
        last_hotkey_cfg: ctx.config.hotkeys.clone(),
        last_locale: ctx.config.general.locale.clone(),
        last_perf_cfg: ctx.config.performance.clone(),
        cached_monitors: Vec::new(),
        cached_placements: BTreeMap::new(),
        widgets,
        last_icon_style: ctx.config.themes.personalization.desktop_icon_style.clone(),
        xaml_styler: deskr_platform_windows::xaml_styler_host::WindowsXamlStylerHost::new(&ctx.os_build),
    }
}

fn create_tray_and_hotkeys(
    headless: bool,
    input_tx: &mpsc::Sender<deskr_platform::HostInputEvent>,
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    render: &HostRenderState,
    config: &Config,
) -> (Option<WindowsTrayIcon>, Option<WindowsHotkeyHost>) {
    if headless { return (None, None); }
    let tray = WindowsTrayIcon::create(input_tx.clone(), wake.clone(), render.catalog.to_tray_labels()).ok();
    let hotkeys = WindowsHotkeyHost::create(input_tx.clone(), wake).ok().map(|mut hk| {
        register_configured_hotkeys(&mut hk, config);
        hk
    });
    (tray, hotkeys)
}

impl WindowsSurfaceAdapter {
    /// Stops background live-wallpaper & XAML workers BEFORE tearing down main-thread Win32 surfaces.
    pub(crate) fn shutdown_surfaces(&mut self) {
        self.live_wallpaper.stop();
        self.xaml_styler.detach_all();
        self.cursor_overlay = None;
        self.backdrop = None;
        self.shell_menu = None;
        self.hotkeys = None;
        self.tray = None;
    }

    pub(crate) fn sync_initial_surfaces(
        &mut self,
        desktop_root: isize,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
    ) {
        self.last_desktop_root = desktop_root;
        self.cached_monitors = monitors.to_vec();
        self.cached_placements = placements.clone();
        let specs = build_window_specs(workspace, placements, monitors);
        if let Ok(created) = self.manager.sync_boxes(desktop_root, &specs) {
            for box_id in created {
                self.ensure_d2d_surface(box_id, &specs);
            }
        }
        self.sync_auxiliary_surfaces(desktop_root, workspace, monitors);
    }

    pub(crate) fn sync_auxiliary_surfaces(
        &mut self,
        desktop_root: isize,
        workspace: &WorkspaceState,
        monitors: &[MonitorDescriptor],
    ) {
        self.dnd.sync_box_targets(&self.manager.hwnd_entries());
        self.sync_backdrop(desktop_root, monitors);
        let eff_unboxed = self.unboxed_enabled && !is_headless_test_desktop();
        self.unboxed.sync(
            &mut self.manager,
            &mut self.renderer,
            eff_unboxed,
            self.desktop_folders.as_ref(),
            desktop_root,
            workspace,
            monitors,
        );
        if !self.last_boxes_visible && let Some(ov) = self.manager.unboxed_overlay() {
            ov.set_visible(false);
        }
        self.restack_all_surfaces(workspace);
    }

    pub(crate) fn restack_all_surfaces(&self, workspace: &WorkspaceState) {
        let order: Vec<BoxId> = workspace.boxes.iter().map(|b| b.id).collect();
        self.restack_with_box_order(&order);
    }

    /// Enforces strict atomic desktop Z-order: `Normal Apps > Boxes > Widgets > UnboxedOverlay > Backdrop > LiveWallpaper`.
    pub(crate) fn restack_with_box_order(&self, box_order_bottom_to_top: &[BoxId]) {
        let bd_hwnd = self.backdrop.as_ref().map(DesktopBackdropWindow::raw_hwnd);
        self.manager.restack_desktop_stack_atomic(
            box_order_bottom_to_top,
            Some(self.widgets.desktop_manager()),
            bd_hwnd,
        );
        self.live_wallpaper.pin_bottom();
    }

    /// Raises `top_box` cleanly above sibling Boxes while keeping Widgets & `UnboxedOverlay` strictly below.
    pub(crate) fn raise_box_within_desktop_layer(&self, workspace: &WorkspaceState, top_box: BoxId) {
        let mut order: Vec<BoxId> = workspace
            .boxes
            .iter()
            .map(|b| b.id)
            .filter(|&id| id != top_box)
            .collect();
        if workspace.boxes.iter().any(|b| b.id == top_box) {
            order.push(top_box);
        }
        self.restack_with_box_order(&order);
    }

    pub(crate) fn ensure_d2d_surface(
        &mut self,
        box_id: BoxId,
        specs: &[(BoxId, DesktopWindowConfig)],
    ) {
        let Some(win) = self.manager.get(box_id) else {
            return;
        };
        let Some((_, cfg)) = specs.iter().find(|(id, _)| *id == box_id) else {
            return;
        };
        let hwnd = win.raw_hwnd();
        win.set_accessible_metadata(
            deskr_platform::AccessibleSurfaceRole::DesktopBox,
            &cfg.title,
            "",
            &format!("deskr.box.{}", box_id.0),
        );
        self.hwnd_to_box.insert(hwnd, box_id);
        let sc = SurfaceConfig {
            width: cfg.width.max(1) as u32,
            height: cfg.height.max(1) as u32,
            dpi: win.current_dpi().max(96) as f32,
            premultiplied_alpha: true,
        };
        if let Ok(sid) = self.renderer.create_surface(NativeSurfaceHandle(hwnd), sc) {
            self.surface_ids.insert(box_id, sid);
        }
    }

    pub(crate) fn sync_backdrop(&mut self, desktop_root: isize, monitors: &[MonitorDescriptor]) {
        if !self.backdrop_enabled {
            self.backdrop = None;
            return;
        }
        let Some(bounds) = deskr_platform_windows::backdrop_window::virtual_work_area(monitors) else {
            return;
        };
        if let Some(ref bd) = self.backdrop {
            bd.reattach(desktop_root);
            bd.reposition_px(bounds);
        } else {
            self.backdrop = DesktopBackdropWindow::create(
                desktop_root, bounds, self.input_tx.clone(), self.wakeup.clone(),
            )
            .ok();
        }
    }

    pub(crate) fn sync_config_side_effects(&mut self, config: &Config, boxes_visible: bool, has_boxes: bool) {
        let mut menu_dirty = false;
        if config.hotkeys != self.last_hotkey_cfg {
            self.last_hotkey_cfg = config.hotkeys.clone();
            if let Some(ref mut hk) = self.hotkeys { register_configured_hotkeys(hk, config); }
        }
        if config.general.locale != self.last_locale {
            self.last_locale = config.general.locale.clone();
            self.render.refresh_visual_prefs(&self.last_locale);
            if let Some(ref mut tray) = self.tray { let _ = tray.set_labels(self.render.catalog.to_tray_labels()); }
            menu_dirty = true;
        }
        if boxes_visible != self.last_boxes_visible {
            self.last_boxes_visible = boxes_visible;
            if let Some(ref mut tray) = self.tray { let _ = tray.set_boxes_visible(boxes_visible); }
            menu_dirty = true;
        }
        if menu_dirty && let Some(ref mut sm) = self.shell_menu {
            crate::host_menus_build::refresh_shell_context_menu(sm, &self.render.catalog, boxes_visible);
        }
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
        let active_dedup = !is_headless_test_desktop() && !self.safe_mode
            && config.general.hide_desktop_icons && has_boxes;
        self.backdrop_enabled = active_dedup;
        self.unboxed_enabled = active_dedup && config.general.unboxed_icons_stay_visible;
        if !self.backdrop_enabled {
            self.backdrop = None;
        } else if self.backdrop.is_none() && self.last_desktop_root != 0 {
            let mons = self.cached_monitors.clone();
            self.sync_backdrop(self.last_desktop_root, &mons);
            self.render.visibility_restack_needed = true;
        }
        self.cursor_overlay = sync_cursor_overlay_instance(
            self.cursor_overlay.take(), is_headless_test_desktop(), self.safe_mode, config,
        );
    }
}

fn sync_cursor_overlay_instance(
    existing: Option<WindowsCursorOverlay>,
    headless: bool,
    safe_mode: bool,
    config: &Config,
) -> Option<WindowsCursorOverlay> {
    let want = !headless && !safe_mode && (config.cursors.click_ripple_enabled || config.cursors.spotlight_enabled);
    if !want { return None; }
    let accent = config.appearance.custom_accent_rgb;
    if let Some(ov) = existing {
        ov.configure(config.cursors.click_ripple_enabled, config.cursors.spotlight_enabled, accent);
        return Some(ov);
    }
    WindowsCursorOverlay::create(config.cursors.click_ripple_enabled, config.cursors.spotlight_enabled, accent).ok()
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
    dnd.update_snapshot(BoxDropSnapshot {
        box_id: dbox.id,
        active_tab: tab.id,
        is_virtual_box: matches!(tab.source, TabSource::Manual | TabSource::RuleBased { .. }),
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
