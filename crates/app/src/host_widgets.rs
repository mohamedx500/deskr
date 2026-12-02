//! Single-process desktop widget surface manager reusing `WindowsDesktopManager` and `D2dRenderer` (`M3`).
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use deskr_core::{BoxId, Config, MonitorDescriptor, RectI32, WidgetId};
use deskr_features::i18n::LocaleCatalog;
use deskr_features::widget_host::WidgetHost;
use deskr_platform::{HostInputEvent, MouseButton, OsVisualPreferences};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::desktop_window::DesktopWindowConfig;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    FrameScene, NativeSurfaceHandle, Point, RendererBackend, SurfaceConfig, WidgetHitRegion,
    WidgetSceneInput, build_widget_scene,
};

use crate::host_widgets_ops::{
    WidgetDragState, apply_drag_move, build_widget_specs, current_local_wall_time,
    dispatch_widget_hit_action, on_note_char, on_note_key, reposition_existing_widgets,
    resolve_widget_tokens, sync_widget_focus_rects,
};

/// Manages single-process desktop-layer widget windows and D2D surfaces (`0` overhead when off).
pub(crate) struct HostWidgetSurfaces {
    manager: WindowsDesktopManager,
    surface_ids: BTreeMap<WidgetId, u64>,
    hwnd_to_widget: BTreeMap<isize, WidgetId>,
    scenes: BTreeMap<WidgetId, FrameScene>,
    hits: BTreeMap<WidgetId, Vec<WidgetHitRegion>>,
    input_rx: mpsc::Receiver<HostInputEvent>,
    drag: Option<WidgetDragState>,
    dirty: bool,
    last_visible: bool,
    last_root: Option<isize>,
}

impl HostWidgetSurfaces {
    pub(crate) fn new(
        lifecycle_tx: Option<mpsc::Sender<deskr_platform::DesktopLifecycleEvent>>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let (input_tx, input_rx) = mpsc::channel();
        let mut manager = WindowsDesktopManager::new(lifecycle_tx, wakeup);
        manager.set_input_sink(input_tx);
        Self {
            manager,
            surface_ids: BTreeMap::new(),
            hwnd_to_widget: BTreeMap::new(),
            scenes: BTreeMap::new(),
            hits: BTreeMap::new(),
            input_rx,
            drag: None,
            dirty: true,
            last_visible: true,
            last_root: None,
        }
    }

    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub(crate) fn pin_widgets_bottom(&self) {
        self.manager.pin_all_windows_bottom();
    }

    pub(crate) fn verify_z_order(&mut self, progman_hwnd: isize) -> bool {
        let drifted = self.manager.hwnd_entries().iter().any(|(id, _)| {
            self.manager
                .get(*id)
                .is_some_and(|w| !w.z_order_placement(progman_hwnd).is_desktop_layer_valid())
        });
        let _ = self.manager.verify_z_order_all(progman_hwnd);
        drifted
    }

    pub(crate) fn resize_dpi(
        &mut self,
        hwnd: isize,
        dpi: u32,
        rect_px: RectI32,
        renderer: &mut D2dRenderer,
    ) -> bool {
        let Some(&wid) = self.hwnd_to_widget.get(&hwnd) else {
            return false;
        };
        if let Some(&sid) = self.surface_ids.get(&wid) {
            let _ = renderer.resize_surface(
                sid,
                rect_px.width.max(1) as u32,
                rect_px.height.max(1) as u32,
                dpi.max(96) as f32,
            );
            let _ = renderer.commit_batch();
            self.dirty = true;
        }
        true
    }

    pub(crate) fn destroy_all(&mut self, renderer: &mut D2dRenderer) {
        if self.surface_ids.is_empty() && self.manager.hwnd_entries().is_empty() {
            return;
        }
        for (_, sid) in std::mem::take(&mut self.surface_ids) {
            let _ = renderer.destroy_surface(sid);
        }
        let _ = self.manager.sync_boxes(0, &[]);
        self.hwnd_to_widget.clear();
        self.scenes.clear();
        self.hits.clear();
        self.drag = None;
        self.last_root = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_and_render(
        &mut self,
        config: &Config,
        widget_host: &WidgetHost,
        desktop_root: Option<isize>,
        monitors: &[MonitorDescriptor],
        boxes_visible: bool,
        catalog: &LocaleCatalog,
        visual_prefs: &OsVisualPreferences,
        os_build: &str,
        renderer: &mut D2dRenderer,
        now_epoch_secs: u64,
    ) -> bool {
        if !config.widgets.enabled || !config.widgets.instances.iter().any(|w| w.enabled) {
            self.destroy_all(renderer);
            return false;
        }
        let Some(root) = desktop_root else {
            return false;
        };
        let mut z_changed = false;
        if self.last_visible != boxes_visible {
            self.manager.set_all_visible(boxes_visible);
            self.last_visible = boxes_visible;
            z_changed = true;
        }
        if !boxes_visible {
            return z_changed;
        }
        let specs = build_widget_specs(&config.widgets, monitors);
        z_changed |= self.reconcile_surfaces(root, &specs, monitors, config, renderer);
        if !self.dirty {
            return z_changed;
        }
        self.dirty = false;
        self.render_active_widgets(
            config, widget_host, catalog, visual_prefs, os_build, renderer, now_epoch_secs,
        );
        z_changed
    }

    fn reconcile_surfaces(
        &mut self,
        root: isize,
        specs: &[(BoxId, DesktopWindowConfig)],
        monitors: &[MonitorDescriptor],
        config: &Config,
        renderer: &mut D2dRenderer,
    ) -> bool {
        let mut z_changed = false;
        let desired: BTreeSet<WidgetId> = specs.iter().map(|(b, _)| WidgetId(b.0)).collect();
        let stale: Vec<WidgetId> = self.surface_ids.keys().copied()
            .filter(|id| !desired.contains(id) || self.manager.get(BoxId(id.0)).is_none_or(|w| !w.is_valid_and_visible()))
            .collect();
        for wid in &stale {
            if let Some(sid) = self.surface_ids.remove(wid) { let _ = renderer.destroy_surface(sid); }
            self.hwnd_to_widget.retain(|_, &mut v| v != *wid);
            self.scenes.remove(wid);
            self.hits.remove(wid);
            self.dirty = true;
            z_changed = true;
        }
        let root_changed = self.last_root != Some(root);
        let needs_sync = root_changed
            || !stale.is_empty()
            || specs.len() != self.manager.hwnd_entries().len()
            || specs.iter().any(|(bid, _)| self.manager.get(*bid).is_none_or(|w| !w.is_valid_and_visible()));
        if needs_sync {
            let res = if root_changed { self.manager.reattach_or_recreate_all(root, specs) } else { self.manager.sync_boxes(root, specs) };
            self.last_root = Some(root);
            z_changed = true;
            if let Ok(recreated) = res {
                for bid in recreated {
                    self.ensure_surface(WidgetId(bid.0), specs, renderer);
                    self.dirty = true;
                }
            }
        }
        for (bid, _) in specs {
            if !self.surface_ids.contains_key(&WidgetId(bid.0)) {
                self.ensure_surface(WidgetId(bid.0), specs, renderer);
                self.dirty = true;
                z_changed = true;
            }
        }
        reposition_existing_widgets(&self.manager, &config.widgets, monitors);
        z_changed
    }

    fn ensure_surface(
        &mut self,
        wid: WidgetId,
        specs: &[(BoxId, DesktopWindowConfig)],
        renderer: &mut D2dRenderer,
    ) {
        let bid = BoxId(wid.0);
        let Some(win) = self.manager.get(bid) else {
            return;
        };
        let Some((_, cfg)) = specs.iter().find(|(id, _)| *id == bid) else {
            return;
        };
        let hwnd = win.raw_hwnd();
        win.set_accessible_metadata(
            deskr_platform::AccessibleSurfaceRole::DesktopWidget,
            &cfg.title,
            "",
            &format!("deskr.widget.{}", wid.0),
        );
        self.hwnd_to_widget.insert(hwnd, wid);
        let sc = SurfaceConfig {
            width: cfg.width.max(1) as u32,
            height: cfg.height.max(1) as u32,
            dpi: win.current_dpi().max(96) as f32,
            premultiplied_alpha: true,
        };
        if let Ok(sid) = renderer.create_surface(NativeSurfaceHandle(hwnd), sc) {
            self.surface_ids.insert(wid, sid);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_active_widgets(
        &mut self,
        config: &Config,
        widget_host: &WidgetHost,
        catalog: &LocaleCatalog,
        visual_prefs: &OsVisualPreferences,
        os_build: &str,
        renderer: &mut D2dRenderer,
        now_epoch_secs: u64,
    ) {
        let dir = catalog.direction();
        let tokens = resolve_widget_tokens(config, visual_prefs, os_build, dir);
        let wt = current_local_wall_time(now_epoch_secs);
        let labels = catalog.widget_labels();
        let mut drew_any = false;
        for inst in config.widgets.instances.iter().filter(|w| w.enabled) {
            let Some(&sid) = self.surface_ids.get(&inst.id) else {
                continue;
            };
            let scene = self.scenes.entry(inst.id).or_default();
            let input = WidgetSceneInput {
                instance: inst,
                width_dip: inst.placement.rect_dip.width,
                height_dip: inst.placement.rect_dip.height,
                dir,
                locale: &catalog.locale,
                local_time: wt,
                unix_secs: now_epoch_secs,
                pomodoro_running: widget_host.is_pomodoro_running(inst.id),
                notes_focused: widget_host.focused_note() == Some(inst.id),
                labels: &labels,
            };
            let hit_list = build_widget_scene(&input, &tokens, scene);
            sync_widget_focus_rects(&self.manager, inst.id, &hit_list);
            self.hits.insert(inst.id, hit_list);
            if renderer.render_frame(sid, scene).is_ok() {
                drew_any = true;
            }
        }
        if drew_any {
            let _ = renderer.commit_batch();
        }
    }

    pub(crate) fn drain_inputs(
        &mut self,
        config: &mut Config,
        widget_host: &mut WidgetHost,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
    ) -> bool {
        let mut mutated = false;
        while let Ok(ev) = self.input_rx.try_recv() {
            if self.apply_single_input(ev, config, widget_host, monitors, now_mono) {
                mutated = true;
                self.dirty = true;
            }
        }
        mutated
    }

    fn apply_single_input(
        &mut self,
        ev: HostInputEvent,
        config: &mut Config,
        widget_host: &mut WidgetHost,
        monitors: &[MonitorDescriptor],
        now_mono: Duration,
    ) -> bool {
        match ev {
            HostInputEvent::MouseDownBox {
                box_id,
                button: MouseButton::Left,
                x_dip,
                y_dip,
                ..
            } => self.on_mouse_down(
                WidgetId(box_id.0),
                x_dip,
                y_dip,
                config,
                widget_host,
                now_mono,
            ),
            HostInputEvent::PointerMovedBox {
                box_id,
                x_dip,
                y_dip,
                ..
            } => apply_drag_move(
                &mut self.drag,
                WidgetId(box_id.0),
                x_dip,
                y_dip,
                config,
                &self.manager,
                monitors,
            ),
            HostInputEvent::MouseUpBox {
                button: MouseButton::Left,
                ..
            } => self.drag.take().is_some(),
            HostInputEvent::CharBox { box_id, ch } => {
                on_note_char(WidgetId(box_id.0), ch, config, widget_host)
            }
            HostInputEvent::KeyDownBox { box_id, key, .. } => {
                on_note_key(WidgetId(box_id.0), key, config, widget_host)
            }
            HostInputEvent::FocusLostBox { box_id }
                if widget_host.focused_note() == Some(WidgetId(box_id.0)) =>
            {
                widget_host.set_focused_note(None);
                self.dirty = true;
                false
            }
            _ => false,
        }
    }

    fn on_mouse_down(
        &mut self,
        wid: WidgetId,
        x_dip: f32,
        y_dip: f32,
        config: &mut Config,
        widget_host: &mut WidgetHost,
        now_mono: Duration,
    ) -> bool {
        let Some(hit_list) = self.hits.get(&wid) else {
            return false;
        };
        let Some(hit) = hit_list
            .iter()
            .find(|h| h.rect.contains(Point::new(x_dip, y_dip)))
        else {
            return false;
        };
        let owner = self.manager.get(BoxId(wid.0)).map_or(0, |w| w.raw_hwnd());
        dispatch_widget_hit_action(
            hit.action,
            wid,
            x_dip,
            y_dip,
            owner,
            &mut self.drag,
            &mut self.dirty,
            config,
            widget_host,
            now_mono,
        )
    }
}
