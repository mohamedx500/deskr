//! Adapter construction, focus/D&D snapshot syncing, and unboxed desktop overlay helpers.
#![cfg(windows)]

#[path = "host_adapter_sync.rs"]
mod sync;
pub(crate) use sync::{box_content_fingerprint, build_window_specs, sync_focus_and_dnd};

use std::collections::BTreeMap;
use std::sync::mpsc;

use deskr_core::{BoxId, BoxPlacement, Config, MonitorDescriptor, WorkspaceState};
use deskr_host::HostRuntimeContext;
use deskr_platform::{
    DesktopLifecycleEvent, DirectoryScanner, HostInputEvent, LiveWallpaperEngine,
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
use deskr_platform_windows::shell_context_menu::WindowsShellContextMenu;
use deskr_platform_windows::tray_icon::WindowsTrayIcon;
use deskr_platform_windows::xaml_styler_host::WindowsXamlStylerHost;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{NativeSurfaceHandle, RendererBackend, SurfaceConfig};

use crate::host_dnd::HostDndCoordinator;
use crate::host_hotkeys::register_configured_hotkeys;
use crate::host_input_actions::workspace_has_desktop_items;
use crate::host_render::HostRenderState;
use crate::host_surface::WindowsSurfaceAdapter;
use crate::host_unboxed::HostUnboxedState;
use crate::host_widgets::HostWidgetSurfaces;

pub(crate) fn is_headless_test_desktop() -> bool {
    std::env::var("DESKR_TEST_HEADLESS_DESKTOP").as_deref() == Ok("1")
}

struct AdapterSubsystems {
    manager: WindowsDesktopManager,
    render: HostRenderState,
    widgets: HostWidgetSurfaces,
    tray: Option<WindowsTrayIcon>,
    hotkeys: Option<WindowsHotkeyHost>,
    shell_menu: Option<WindowsShellContextMenu>,
    cursor_overlay: Option<WindowsCursorOverlay>,
    dnd: HostDndCoordinator,
    input_tx: mpsc::Sender<HostInputEvent>,
    input_rx: mpsc::Receiver<HostInputEvent>,
}

fn create_adapter_subsystems(
    ctx: &HostRuntimeContext,
    headless: bool,
    window_events_tx: mpsc::Sender<DesktopLifecycleEvent>,
    wakeup: &HostWakeupSignal,
) -> AdapterSubsystems {
    let (input_tx, input_rx) = mpsc::channel();
    let wake = Some(wakeup.notifier());
    let render = HostRenderState::new(
        &ctx.config,
        ctx.paths.preblur_cache_dir.clone(),
        ctx.os_build.clone(),
        wake.clone(),
    );
    let mut manager = WindowsDesktopManager::new(Some(window_events_tx.clone()), wake.clone());
    manager.set_input_sink(input_tx.clone());
    let widgets = HostWidgetSurfaces::new(Some(window_events_tx), wake.clone());
    let (tray, hotkeys) = create_tray_and_hotkeys(headless, &input_tx, wake, &render, &ctx.config);
    let shell_menu = crate::host_menus_build::create_shell_context_menu(
        headless || ctx.safe_mode,
        &render.catalog,
        true,
    );
    let cursor_overlay =
        sync::sync_cursor_overlay_instance(None, headless, ctx.safe_mode, &ctx.config);
    let mut dnd = HostDndCoordinator::default();
    dnd.set_wakeup(Some(wakeup.notifier()));
    AdapterSubsystems {
        manager,
        render,
        widgets,
        tray,
        hotkeys,
        shell_menu,
        cursor_overlay,
        dnd,
        input_tx,
        input_rx,
    }
}

pub(crate) fn create_windows_adapter(
    ctx: &HostRuntimeContext,
    initial_shell_items: &[deskr_core::JournaledDesktopItem],
    window_events_tx: mpsc::Sender<DesktopLifecycleEvent>,
    wakeup: &HostWakeupSignal,
) -> WindowsSurfaceAdapter {
    let headless = is_headless_test_desktop();
    let sub = create_adapter_subsystems(ctx, headless, window_events_tx, wakeup);
    let desktop_folders = WindowsFilesystem.desktop_folders().ok();
    let has_boxed = workspace_has_desktop_items(ctx.doc.state(), desktop_folders.as_ref());
    let active_dedup =
        !headless && !ctx.safe_mode && ctx.config.general.hide_desktop_icons && has_boxed;
    let unboxed_enabled = active_dedup && ctx.config.general.unboxed_icons_stay_visible;
    let saved_unboxed = ctx
        .store
        .as_ref()
        .and_then(|s| s.load_unboxed_positions().ok())
        .unwrap_or_default();
    let xaml_styler = WindowsXamlStylerHost::with_wakeup(&ctx.os_build, Some(wakeup.notifier()));
    WindowsSurfaceAdapter {
        host: WindowsDesktopHost,
        manager: sub.manager,
        renderer: D2dRenderer::new_lazy(!headless),
        surface_ids: BTreeMap::new(),
        hwnd_to_box: BTreeMap::new(),
        safe_mode: ctx.safe_mode,
        unboxed_enabled,
        backdrop_enabled: active_dedup,
        native_icons_hidden_by_deskr: false,
        desktop_folders,
        unboxed: HostUnboxedState::with_initial_state(saved_unboxed, initial_shell_items.to_vec()),
        render: sub.render,
        dnd: sub.dnd,
        input_tx: sub.input_tx,
        input_rx: sub.input_rx,
        wakeup: Some(wakeup.notifier()),
        backdrop: None,
        last_backdrop_state: None,
        live_wallpaper: WindowsLiveWallpaperEngine::new(),
        cursor_overlay: sub.cursor_overlay,
        tray: sub.tray,
        shell_menu: sub.shell_menu,
        hotkeys: sub.hotkeys,
        last_boxes_visible: true,
        last_desktop_root: 0,
        last_hotkey_cfg: ctx.config.hotkeys.clone(),
        last_locale: ctx.config.general.locale.clone(),
        last_perf_cfg: ctx.config.performance.clone(),
        cached_monitors: Vec::new(),
        cached_placements: BTreeMap::new(),
        cached_box_fingerprints: BTreeMap::new(),
        widgets: sub.widgets,
        last_icon_style: ctx.config.themes.personalization.desktop_icon_style.clone(),
        xaml_styler,
    }
}

fn create_tray_and_hotkeys(
    headless: bool,
    input_tx: &mpsc::Sender<HostInputEvent>,
    wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    render: &HostRenderState,
    config: &Config,
) -> (Option<WindowsTrayIcon>, Option<WindowsHotkeyHost>) {
    if headless {
        return (None, None);
    }
    let tray = WindowsTrayIcon::create(
        input_tx.clone(),
        wake.clone(),
        render.catalog.to_tray_labels(),
    )
    .ok();
    let hotkeys = WindowsHotkeyHost::create(input_tx.clone(), wake)
        .ok()
        .map(|mut hk| {
            register_configured_hotkeys(&mut hk, config);
            hk
        });
    (tray, hotkeys)
}

impl WindowsSurfaceAdapter {
    /// Stops background live-wallpaper & XAML workers BEFORE tearing down main-thread Win32 surfaces.
    pub(crate) fn shutdown_surfaces(&mut self) {
        self.dnd.sync_desktop_targets(&[]);
        self.live_wallpaper.stop();
        self.xaml_styler.detach_all();
        self.cursor_overlay = None;
        self.backdrop = None;
        self.last_backdrop_state = None;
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
        self.sync_auxiliary_surfaces(desktop_root, workspace, monitors, true);
    }

    pub(crate) fn sync_auxiliary_surfaces(
        &mut self,
        desktop_root: isize,
        workspace: &WorkspaceState,
        monitors: &[MonitorDescriptor],
        boxes_changed: bool,
    ) {
        self.dnd.sync_box_targets(&self.manager.hwnd_entries());
        let prev_bd = self.backdrop.as_ref().map(DesktopBackdropWindow::raw_hwnd);
        let prev_ov = self.manager.unboxed_overlay().map(|w| w.raw_hwnd());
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
        if (!self.last_boxes_visible || !self.native_icons_hidden_by_deskr)
            && let Some(ov) = self.manager.unboxed_overlay()
        {
            ov.set_visible(false);
        }
        self.sync_desktop_drop_targets();
        let next_bd = self.backdrop.as_ref().map(DesktopBackdropWindow::raw_hwnd);
        let next_ov = self.manager.unboxed_overlay().map(|w| w.raw_hwnd());
        if boxes_changed {
            self.restack_all_surfaces(workspace);
        } else if next_bd != prev_bd || next_ov != prev_ov {
            self.pin_auxiliary_surfaces_bottom();
        }
    }

    pub(crate) fn sync_desktop_drop_targets(&mut self) {
        let mut hwnds = Vec::with_capacity(2);
        if let Some(ov) = self.manager.unboxed_overlay() {
            hwnds.push(ov.raw_hwnd());
        }
        if let Some(ref bd) = self.backdrop {
            hwnds.push(bd.raw_hwnd());
        }
        self.dnd.sync_desktop_targets(&hwnds);
    }

    pub(crate) fn restack_all_surfaces(&self, workspace: &WorkspaceState) {
        let order = self.ordered_box_ids_focused_top(workspace.boxes.iter().map(|b| b.id));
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

    /// Pins ONLY auxiliary desktop surfaces (`UnboxedOverlay > Backdrop > LiveWallpaper`) strictly
    /// beneath all existing Boxes and Widgets without touching any Box `HWND`.
    pub(crate) fn pin_auxiliary_surfaces_bottom(&self) {
        let bd_hwnd = self.backdrop.as_ref().map(DesktopBackdropWindow::raw_hwnd);
        self.manager.pin_auxiliary_below_boxes(bd_hwnd);
        self.live_wallpaper.pin_bottom();
    }

    /// Raises `top_box` cleanly above sibling Boxes while keeping Widgets & `UnboxedOverlay` strictly below.
    pub(crate) fn raise_box_within_desktop_layer(
        &self,
        workspace: &WorkspaceState,
        top_box: BoxId,
    ) {
        let bd_hwnd = self.backdrop.as_ref().map(DesktopBackdropWindow::raw_hwnd);
        if self.manager.is_desktop_stack_z_order_valid(
            self.last_desktop_root,
            Some(top_box),
            Some(self.widgets.desktop_manager()),
            bd_hwnd,
        ) {
            return;
        }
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
            if !self.native_icons_hidden_by_deskr && self.backdrop.is_some() {
                self.dnd.sync_desktop_targets(
                    &self
                        .manager
                        .unboxed_overlay()
                        .map(|w| w.raw_hwnd())
                        .into_iter()
                        .collect::<Vec<_>>(),
                );
                self.backdrop = None;
                self.last_backdrop_state = None;
            }
            return;
        }
        let Some(bounds) = deskr_platform_windows::backdrop_window::virtual_work_area(monitors)
        else {
            return;
        };
        if let Some(ref bd) = self.backdrop {
            let prev = self.last_backdrop_state;
            if prev.is_none_or(|(r, _)| r != desktop_root) {
                bd.reattach(desktop_root);
            }
            if prev.is_none_or(|(_, b)| b != bounds) {
                bd.reposition_px(bounds);
            }
            self.last_backdrop_state = Some((desktop_root, bounds));
        } else {
            self.backdrop = DesktopBackdropWindow::create(
                desktop_root,
                bounds,
                self.input_tx.clone(),
                self.wakeup.clone(),
            )
            .ok();
            self.last_backdrop_state = self.backdrop.as_ref().map(|_| (desktop_root, bounds));
        }
    }
}
