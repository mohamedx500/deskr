//! Zero-injection pure-Rust Direct2D Start Launcher surface runtime (`< 10 ms` open, instant search).
#![cfg(windows)]

use deskr_core::{Config, MonitorDescriptor, RectI32, dip_to_px};
use deskr_features::icon_viewport::IconViewportCoordinator;
use deskr_platform_windows::chrome_window::{ChromeWindowEvent, WindowsChromeWindow};
use deskr_platform_windows::start_menu_data::{
    StartShortcutItem, current_windows_user_name, open_quick_folder, scan_recent_shortcuts,
    scan_start_menu_shortcuts, trigger_start_power_action,
};
use deskr_platform_windows::taskbar_shell_data::shell_open_path;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    DesignTokens, FrameScene, LayoutDirection, NativeSurfaceHandle, RendererBackend,
    StartAppView, StartFolderKind, StartMenuHitRegion, StartMenuHitTarget, StartMenuSceneInput,
    StartPowerKind, SurfaceConfig, TASKBAR_HEIGHT_DIP, build_start_menu_scene,
    start_menu_dimensions_dip,
};

use crate::host_personalization::resolve_path_icons;

const VK_BACK: u16 = 0x08;
const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;
const VK_UP: u16 = 0x26;
const VK_DOWN: u16 = 0x28;

#[derive(Default)]
pub(crate) struct HostStartMenuState {
    win: Option<WindowsChromeWindow>,
    sid: Option<u64>,
    scene: FrameScene,
    hits: Vec<StartMenuHitRegion>,
    all_apps: Vec<StartShortcutItem>,
    recent_items: Vec<StartShortcutItem>,
    user_name: String,
    search_query: String,
    selected_app: usize,
    hovered: Option<StartMenuHitTarget>,
    open: bool,
    dirty: bool,
}

impl HostStartMenuState {
    #[must_use]
    pub(crate) const fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn toggle_open(
        &mut self,
        config: &Config,
        primary: &MonitorDescriptor,
        renderer: &mut D2dRenderer,
    ) {
        if self.open {
            self.close();
            return;
        }
        if self.all_apps.is_empty() {
            self.all_apps = scan_start_menu_shortcuts();
            self.user_name = current_windows_user_name();
        }
        self.recent_items = scan_recent_shortcuts();
        self.search_query.clear();
        self.selected_app = 0;
        self.hovered = None;
        let rect = compute_start_rect(config, primary);
        let dpi = primary.dpi.max(96);
        self.ensure_window(rect, dpi, renderer);
        if let Some(ref mut win) = self.win {
            win.set_bounds_px(rect);
            if let Some(sid) = self.sid {
                let _ = renderer.resize_surface(sid, rect.width as u32, rect.height as u32, dpi as f32);
            }
            win.set_visible(true, true);
            self.open = true;
            self.dirty = true;
        }
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.search_query.clear();
        self.hovered = None;
        if let Some(ref mut win) = self.win {
            win.set_visible(false, false);
        }
    }

    pub(crate) fn teardown(&mut self, renderer: &mut D2dRenderer) {
        self.close();
        if let Some(sid) = self.sid.take() {
            let _ = renderer.destroy_surface(sid);
        }
        self.win = None;
        self.hits.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_and_render(
        &mut self,
        config: &Config,
        primary: &MonitorDescriptor,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
    ) {
        if !self.open {
            return;
        }
        let events = self.win.as_ref().map_or_else(Vec::new, WindowsChromeWindow::drain_events);
        if !events.is_empty() {
            self.dirty = true;
            self.handle_events(&events);
        }
        if !self.open || !self.dirty {
            return;
        }
        self.dirty = false;
        self.render_frame(config, primary.dpi.max(96), tokens, dir, locale, renderer, icons);
    }

    fn ensure_window(&mut self, rect: RectI32, dpi: u32, renderer: &mut D2dRenderer) {
        if self.win.is_some() {
            return;
        }
        if let Ok(win) = WindowsChromeWindow::new("deskr_start_menu", rect, false) {
            let sc = SurfaceConfig {
                width: rect.width as u32,
                height: rect.height as u32,
                dpi: dpi as f32,
                premultiplied_alpha: true,
            };
            if let Ok(sid) = renderer.create_surface(NativeSurfaceHandle(win.raw_hwnd()), sc) {
                self.sid = Some(sid);
                self.win = Some(win);
            }
        }
    }

    fn filtered_apps(&self) -> Vec<&StartShortcutItem> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.all_apps
            .iter()
            .filter(|a| q.is_empty() || a.title.to_ascii_lowercase().contains(&q))
            .take(24)
            .collect()
    }

    fn handle_events(&mut self, events: &[ChromeWindowEvent]) {
        for &ev in events {
            match ev {
                ChromeWindowEvent::FocusLost => {
                    self.close();
                    return;
                }
                ChromeWindowEvent::MouseMove { x_dip, y_dip } => {
                    self.hovered = self.hit_test(x_dip, y_dip);
                }
                ChromeWindowEvent::LeftClick { x_dip, y_dip } => {
                    if let Some(target) = self.hit_test(x_dip, y_dip) {
                        self.activate_target(target);
                    }
                }
                ChromeWindowEvent::CharInput(ch) => {
                    if self.search_query.len() < 48 {
                        self.search_query.push(ch);
                        self.selected_app = 0;
                    }
                }
                ChromeWindowEvent::KeyDown(vk) => self.handle_key(vk),
                ChromeWindowEvent::RightClick { .. } => {}
            }
        }
    }

    fn handle_key(&mut self, vk: u16) {
        let count = self.filtered_apps().len();
        match vk {
            VK_ESCAPE => self.close(),
            VK_BACK => {
                self.search_query.pop();
                self.selected_app = 0;
            }
            VK_UP => self.selected_app = self.selected_app.saturating_sub(1),
            VK_DOWN if count > 0 => self.selected_app = (self.selected_app + 1).min(count - 1),
            VK_RETURN => {
                if let Some(path) = self.filtered_apps().get(self.selected_app).map(|a| a.path.clone()) {
                    shell_open_path(&path);
                    self.close();
                }
            }
            _ => {}
        }
    }

    fn activate_target(&mut self, target: StartMenuHitTarget) {
        match target {
            StartMenuHitTarget::SearchBox => {}
            StartMenuHitTarget::AppItem(idx) => {
                if let Some(path) = self.filtered_apps().get(idx).map(|a| a.path.clone()) {
                    shell_open_path(&path);
                    self.close();
                }
            }
            StartMenuHitTarget::RecentItem(idx) => {
                if let Some(path) = self.recent_items.get(idx).map(|a| a.path.clone()) {
                    shell_open_path(&path);
                    self.close();
                }
            }
            StartMenuHitTarget::Folder(kind) => {
                let name = match kind {
                    StartFolderKind::Documents => "documents",
                    StartFolderKind::Downloads => "downloads",
                    StartFolderKind::Pictures => "pictures",
                    StartFolderKind::Settings => "settings",
                };
                open_quick_folder(name);
                self.close();
            }
            StartMenuHitTarget::Power(kind) => {
                trigger_start_power_action(kind == StartPowerKind::Lock);
                self.close();
            }
        }
    }

    fn hit_test(&self, x_dip: f32, y_dip: f32) -> Option<StartMenuHitTarget> {
        self.hits
            .iter()
            .find(|h| x_dip >= h.rect.x && y_dip >= h.rect.y && x_dip < h.rect.right() && y_dip < h.rect.bottom())
            .map(|h| h.target)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_frame(
        &mut self,
        config: &Config,
        dpi: u32,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
    ) {
        let Some(sid) = self.sid else {
            return;
        };
        let filtered: Vec<StartShortcutItem> = self.filtered_apps().into_iter().cloned().collect();
        let bitmaps = resolve_path_icons(&filtered, |a| Some(a.path.as_path()), 32.0, dpi as f32, icons, renderer);
        let app_views: Vec<StartAppView<'_>> = filtered
            .iter()
            .zip(bitmaps.iter())
            .map(|(a, &icon)| StartAppView { title: &a.title, icon })
            .collect();
        let rec_views: Vec<StartAppView<'_>> = self
            .recent_items
            .iter()
            .map(|r| StartAppView { title: &r.title, icon: None })
            .collect();
        let input = StartMenuSceneInput {
            preset: config.themes.personalization.start_menu_style,
            search_query: &self.search_query,
            apps: &app_views,
            recent: &rec_views,
            user_name: &self.user_name,
            selected_app: self.selected_app.min(app_views.len().saturating_sub(1)),
            hovered: self.hovered,
        };
        self.hits = build_start_menu_scene(&input, tokens, dir, locale, &mut self.scene);
        if renderer.render_frame_deferred(sid, &self.scene).is_ok() {
            let _ = renderer.commit_batch();
        }
    }
}

fn compute_start_rect(config: &Config, primary: &MonitorDescriptor) -> RectI32 {
    let dpi = primary.dpi.max(96);
    let (w_dip, h_dip) = start_menu_dimensions_dip(config.themes.personalization.start_menu_style);
    let w_px = dip_to_px(w_dip, dpi);
    let h_px = dip_to_px(h_dip, dpi);
    let tb_px = dip_to_px(TASKBAR_HEIGHT_DIP + 10.0, dpi);
    let x = match config.themes.personalization.taskbar_alignment {
        Some(deskr_core::TaskbarAlignment::Left) => primary.bounds_px.x + dip_to_px(12.0, dpi),
        _ => primary.bounds_px.x + (primary.bounds_px.width - w_px) / 2,
    };
    let y = primary.bounds_px.y + primary.bounds_px.height - tb_px - h_px;
    RectI32 {
        x: x.max(primary.bounds_px.x + 8),
        y: y.max(primary.bounds_px.y + 8),
        width: w_px,
        height: h_px,
    }
}
