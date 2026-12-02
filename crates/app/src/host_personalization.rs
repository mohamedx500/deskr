//! Zero-injection pure-Rust Direct2D/DirectComposition Taskbar/Dock & Start Menu host coordinator.
#![cfg(windows)]

use std::time::Duration;

use deskr_core::{
    Config, DesktopIconStyleConfig, MonitorDescriptor, RectI32, TaskbarAlignment, dip_to_px,
    px_to_dip,
};
use deskr_features::icon_viewport::IconViewportCoordinator;
use deskr_platform_windows::chrome_window::{ChromeWindowEvent, WindowsChromeWindow};
use deskr_platform_windows::personalization_os_theme::set_native_taskbar_visibility;
use deskr_platform_windows::taskbar_shell_data::{
    LiveTaskbarStatus, TaskbarRuntimeItem, activate_or_toggle_taskbar_item,
    enumerate_taskbar_items, is_foreground_fullscreen_on_rect, open_windows_notifications,
    open_windows_quick_settings, read_live_taskbar_status,
};
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    DesignTokens, FrameScene, LayoutDirection, NativeSurfaceHandle, RendererBackend, SurfaceConfig,
    TASKBAR_HEIGHT_DIP, TaskbarAppView, TaskbarHitRegion, TaskbarHitTarget, TaskbarSceneInput,
    TaskbarStatusView, build_taskbar_scene,
};

use crate::host_personalization_start::HostStartMenuState;

/// Owns Deskr's zero-injection Taskbar/Dock surface, Start Launcher surface, and Peek Native Tray state.
#[derive(Default)]
pub(crate) struct HostPersonalizationSurfaces {
    taskbar_win: Option<WindowsChromeWindow>,
    taskbar_sid: Option<u64>,
    taskbar_scene: FrameScene,
    taskbar_hits: Vec<TaskbarHitRegion>,
    taskbar_items: Vec<TaskbarRuntimeItem>,
    taskbar_status: Option<LiveTaskbarStatus>,
    taskbar_hovered: Option<TaskbarHitTarget>,
    peek_tray_active: bool,
    fullscreen_hidden: bool,
    last_refresh_mono: Duration,
    last_icon_style: DesktopIconStyleConfig,
    last_start_hotkey_sig: (bool, String),
    start_menu: HostStartMenuState,
    pub(crate) hotkey_start_toggle: bool,
}

impl HostPersonalizationSurfaces {
    /// Returns `(icon_style_changed, start_hotkey_changed)` for config side-effect syncing.
    pub(crate) fn check_config_deltas(&mut self, config: &Config) -> (bool, bool) {
        let icon_changed = config.themes.personalization.desktop_icon_style != self.last_icon_style;
        if icon_changed {
            self.last_icon_style = config.themes.personalization.desktop_icon_style.clone();
        }
        let sig = (
            config.themes.personalization.wants_deskr_start_menu(),
            config.themes.personalization.start_menu_hotkey.clone(),
        );
        let hk_changed = sig != self.last_start_hotkey_sig;
        if hk_changed {
            self.last_start_hotkey_sig = sig;
        }
        (icon_changed, hk_changed)
    }

    /// Synchronizes Taskbar & Start Menu surfaces, drains pointer/keyboard input, and renders cleanly.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_and_render(
        &mut self,
        config: &Config,
        monitors: &[MonitorDescriptor],
        safe_mode: bool,
        peek_tray_toggle: bool,
        start_menu_toggle: bool,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        now_mono: Duration,
    ) {
        let headless = crate::host_adapter::is_headless_test_desktop();
        let want_taskbar = !headless && !safe_mode && config.themes.personalization.wants_deskr_taskbar_surface();
        let want_start = !headless && !safe_mode && config.themes.personalization.wants_deskr_start_menu();
        let toggle_start = start_menu_toggle || std::mem::take(&mut self.hotkey_start_toggle);

        if peek_tray_toggle && want_taskbar {
            self.toggle_peek_native_tray();
        }
        if !want_taskbar {
            self.teardown_taskbar(renderer);
        } else if let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) {
            self.step_taskbar(config, primary, tokens, dir, locale, renderer, icons, now_mono);
        }

        if !want_start {
            self.start_menu.teardown(renderer);
        } else if let Some(primary) = monitors.iter().find(|m| m.is_primary).or(monitors.first()) {
            if toggle_start {
                self.start_menu.toggle_open(config, primary, renderer);
            }
            self.start_menu.step_and_render(config, primary, tokens, dir, locale, renderer, icons);
        }
    }

    fn toggle_peek_native_tray(&mut self) {
        self.peek_tray_active = !self.peek_tray_active;
        set_native_taskbar_visibility(self.peek_tray_active);
    }

    #[allow(clippy::too_many_arguments)]
    fn step_taskbar(
        &mut self,
        config: &Config,
        primary: &MonitorDescriptor,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        now_mono: Duration,
    ) {
        let dpi = primary.dpi.max(96);
        let h_px = dip_to_px(TASKBAR_HEIGHT_DIP, dpi).max(40);
        let full_w = primary.bounds_px.width.max(320);
        let peek_margin_px = if self.peek_tray_active { dip_to_px(260.0, dpi) } else { 0 };
        let rect_px = RectI32 {
            x: primary.bounds_px.x,
            y: primary.bounds_px.y + primary.bounds_px.height - h_px,
            width: (full_w - peek_margin_px).max(320),
            height: h_px,
        };
        self.ensure_taskbar_window(rect_px, dpi, renderer);
        let Some(ref mut win) = self.taskbar_win else {
            return;
        };
        let refresh_due = self.taskbar_status.is_none()
            || now_mono.saturating_sub(self.last_refresh_mono) >= Duration::from_millis(500);
        let mut dirty = refresh_due;
        if refresh_due {
            self.last_refresh_mono = now_mono;
            self.fullscreen_hidden = is_foreground_fullscreen_on_rect(primary.bounds_px);
            self.taskbar_items = enumerate_taskbar_items();
            self.taskbar_status = Some(read_live_taskbar_status());
        }
        let should_show = !self.fullscreen_hidden;
        if win.is_visible() != should_show {
            win.set_visible(should_show, false);
            dirty = true;
        }
        let events = win.drain_events();
        if !events.is_empty() {
            dirty = true;
            self.handle_taskbar_events(&events, config, primary, renderer);
        }
        if should_show && dirty {
            self.render_taskbar(config, rect_px, dpi, tokens, dir, locale, renderer, icons);
        }
    }

    fn ensure_taskbar_window(&mut self, rect_px: RectI32, dpi: u32, renderer: &mut D2dRenderer) {
        if self.taskbar_win.is_none()
            && let Ok(win) = WindowsChromeWindow::new("deskr_taskbar", rect_px, true)
        {
            let sc = SurfaceConfig {
                width: rect_px.width as u32,
                height: rect_px.height as u32,
                dpi: dpi as f32,
                premultiplied_alpha: true,
            };
            if let Ok(sid) = renderer.create_surface(NativeSurfaceHandle(win.raw_hwnd()), sc) {
                self.taskbar_sid = Some(sid);
                self.taskbar_win = Some(win);
            }
        }
        if let Some(ref mut win) = self.taskbar_win
            && win.bounds_px() != rect_px
        {
            win.set_bounds_px(rect_px);
            if let Some(sid) = self.taskbar_sid {
                let _ = renderer.resize_surface(sid, rect_px.width as u32, rect_px.height as u32, dpi as f32);
            }
        }
    }

    fn handle_taskbar_events(
        &mut self,
        events: &[ChromeWindowEvent],
        config: &Config,
        primary: &MonitorDescriptor,
        renderer: &mut D2dRenderer,
    ) {
        for &ev in events {
            match ev {
                ChromeWindowEvent::MouseMove { x_dip, y_dip } => {
                    self.taskbar_hovered = self.hit_test_taskbar(x_dip, y_dip);
                }
                ChromeWindowEvent::LeftClick { x_dip, y_dip } => {
                    if let Some(target) = self.hit_test_taskbar(x_dip, y_dip) {
                        self.dispatch_taskbar_click(target, config, primary, renderer);
                    }
                }
                ChromeWindowEvent::RightClick { .. } => {
                    self.toggle_peek_native_tray();
                }
                _ => {}
            }
        }
    }

    fn dispatch_taskbar_click(
        &mut self,
        target: TaskbarHitTarget,
        config: &Config,
        primary: &MonitorDescriptor,
        renderer: &mut D2dRenderer,
    ) {
        match target {
            TaskbarHitTarget::StartButton => {
                if config.themes.personalization.wants_deskr_start_menu() {
                    self.start_menu.toggle_open(config, primary, renderer);
                } else {
                    self.toggle_peek_native_tray();
                }
            }
            TaskbarHitTarget::AppButton(idx) => {
                if let Some(item) = self.taskbar_items.get(idx) {
                    activate_or_toggle_taskbar_item(item);
                }
            }
            TaskbarHitTarget::PeekNativeTray => self.toggle_peek_native_tray(),
            TaskbarHitTarget::InputLang => open_windows_quick_settings(),
            TaskbarHitTarget::QuickSettings => open_windows_quick_settings(),
            TaskbarHitTarget::ClockNotifications => open_windows_notifications(),
        }
    }

    fn hit_test_taskbar(&self, x_dip: f32, y_dip: f32) -> Option<TaskbarHitTarget> {
        self.taskbar_hits
            .iter()
            .find(|h| x_dip >= h.rect.x && y_dip >= h.rect.y && x_dip < h.rect.right() && y_dip < h.rect.bottom())
            .map(|h| h.target)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_taskbar(
        &mut self,
        config: &Config,
        rect_px: RectI32,
        dpi: u32,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
    ) {
        let Some(sid) = self.taskbar_sid else {
            return;
        };
        let bitmaps = resolve_path_icons(
            &self.taskbar_items,
            |i| i.icon_or_launch_path.as_deref(),
            24.0,
            dpi as f32,
            icons,
            renderer,
        );
        let views: Vec<TaskbarAppView<'_>> = self
            .taskbar_items
            .iter()
            .zip(bitmaps.iter())
            .map(|(it, &icon)| TaskbarAppView {
                title: &it.title,
                icon,
                is_running: it.is_running,
                is_active: it.is_active,
            })
            .collect();
        let st = self.taskbar_status.as_ref();
        let pers = &config.themes.personalization;
        let input = TaskbarSceneInput {
            width_dip: px_to_dip(rect_px.width, dpi),
            height_dip: px_to_dip(rect_px.height, dpi),
            preset: pers.taskbar_style,
            alignment: pers.taskbar_alignment.unwrap_or(TaskbarAlignment::Center),
            opacity_pct: pers.taskbar_opacity_pct,
            tint_rgb: pers.taskbar_tint_rgb,
            apps: &views,
            status: TaskbarStatusView {
                time_text: st.map_or("", |s| s.time_text.as_str()),
                date_text: st.map_or("", |s| s.date_text.as_str()),
                input_lang: st.map_or("ENG", |s| s.input_lang.as_str()),
                peek_tray_active: self.peek_tray_active,
            },
            hovered: self.taskbar_hovered,
            start_open: self.start_menu.is_open(),
        };
        self.taskbar_hits = build_taskbar_scene(&input, tokens, dir, locale, &mut self.taskbar_scene);
        if renderer.render_frame_deferred(sid, &self.taskbar_scene).is_ok() {
            let _ = renderer.commit_batch();
        }
    }

    fn teardown_taskbar(&mut self, renderer: &mut D2dRenderer) {
        if let Some(sid) = self.taskbar_sid.take() {
            let _ = renderer.destroy_surface(sid);
        }
        if self.taskbar_win.take().is_some() || self.peek_tray_active {
            self.peek_tray_active = false;
            set_native_taskbar_visibility(true);
        }
        self.taskbar_hits.clear();
        self.taskbar_hovered = None;
    }
}

pub(crate) fn resolve_path_icons<T>(
    items: &[T],
    path_fn: impl Fn(&T) -> Option<&std::path::Path>,
    size_dip: f32,
    dpi_f: f32,
    icons: &mut IconViewportCoordinator,
    renderer: &mut D2dRenderer,
) -> Vec<Option<deskr_ui_kit::BitmapId>> {
    let mut out = vec![None; items.len()];
    let mut queries = Vec::new();
    let mut indices = Vec::new();
    for (idx, it) in items.iter().enumerate() {
        if let Some(p) = path_fn(it) {
            let s = p.to_string_lossy().into_owned();
            queries.push((deskr_core::IconSourceKey::Path(s), p.to_path_buf(), None));
            indices.push(idx);
        }
    }
    if !queries.is_empty() {
        let resolved = icons.resolve_unboxed_icons(&queries, size_dip, dpi_f, renderer);
        for (idx, bmp) in indices.into_iter().zip(resolved) {
            out[idx] = bmp;
        }
    }
    out
}
