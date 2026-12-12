//! Windows `--center` Control Center runtime bridge (exits cleanly on `WM_CLOSE`).
#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use deskr_center::{
    CenterError, CenterEvent, CenterLaunchTarget, CenterNavTab, CenterPlatformBridge,
    run_with_bridge_target,
};
use deskr_core::{BoxId, Config, CursorRole};
use deskr_ipc::{ClientMode, IpcError, IpcRequest, IpcResponse};
use deskr_platform::{
    Clipboard, OsVisualPreferences, SystemMetadata, VerifiedUpdateOutcome,
    VisualPreferencesProvider, check_signed_release_store_aware,
};
use deskr_platform_windows::center_window::{CenterWindow, CenterWindowEvent};
use deskr_platform_windows::clipboard::WindowsClipboard;
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::security::WindowsSystemMetadata;
use deskr_platform_windows::update_winhttp::WindowsUpdateClient;
use deskr_platform_windows::visual_prefs::WindowsVisualPreferencesProvider;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{BitmapId, NativeSurfaceHandle, RendererBackend};

use crate::center_thumbs::CenterThumbCache;
use crate::crash_hook::resolve_storage_paths;

struct WindowsCenterBridge {
    window: Option<CenterWindow>,
    renderer: D2dRenderer,
    ipc: Option<WindowsIpcClient>,
    host_spawn_attempted: bool,
    os_build: String,
    cursors_dir: std::path::PathBuf,
    thumbs: CenterThumbCache,
}

impl WindowsCenterBridge {
    fn new() -> Self {
        let mut host_spawn_attempted = false;
        let ipc = connect_or_spawn_host(&mut host_spawn_attempted);
        let os_build = WindowsSystemMetadata.os_build_string();
        let cursors_dir = resolve_storage_paths().cursors_dir;
        Self {
            window: None,
            renderer: D2dRenderer::default(),
            ipc,
            host_spawn_attempted,
            os_build,
            cursors_dir,
            thumbs: CenterThumbCache::default(),
        }
    }
}

fn connect_or_spawn_host(spawn_attempted: &mut bool) -> Option<WindowsIpcClient> {
    if let Ok(client) = WindowsIpcClient::connect_default(ClientMode::Center, 500) {
        return Some(client);
    }
    if *spawn_attempted || std::env::var("DESKR_NO_AUTOSTART_HOST").as_deref() == Ok("1") {
        return None;
    }
    *spawn_attempted = true;
    if let Ok(exe) = std::env::current_exe()
        && spawn_on_default_desktop(&exe, &["--host"]).is_ok()
    {
        let deadline = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < deadline {
            if let Ok(client) = WindowsIpcClient::connect_default(ClientMode::Center, 200) {
                return Some(client);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    None
}

impl CenterPlatformBridge for WindowsCenterBridge {
    fn create_window(
        &mut self,
        title: &str,
        width_px: i32,
        height_px: i32,
    ) -> Result<(NativeSurfaceHandle, u32, u32, u32), CenterError> {
        let win = CenterWindow::create(title, width_px, height_px)?;
        let raw = win.raw_hwnd();
        let (w, h, dpi) = win.client_size_and_dpi();
        self.window = Some(win);
        Ok((NativeSurfaceHandle(raw), w, h, dpi))
    }

    fn renderer_mut(&mut self) -> &mut dyn RendererBackend {
        &mut self.renderer
    }

    fn drain_events(&mut self) -> Vec<CenterEvent> {
        let Some(ref win) = self.window else {
            return Vec::new();
        };
        win.drain_events()
            .into_iter()
            .map(|ev| match ev {
                CenterWindowEvent::Resized {
                    width_px,
                    height_px,
                    dpi,
                } => CenterEvent::Resized {
                    width_px,
                    height_px,
                    dpi,
                },
                CenterWindowEvent::PointerMoved { x_dip, y_dip } => {
                    CenterEvent::PointerMoved { x_dip, y_dip }
                }
                CenterWindowEvent::Clicked { x_dip, y_dip } => {
                    CenterEvent::Clicked { x_dip, y_dip }
                }
                CenterWindowEvent::Wheel { delta_y } => CenterEvent::Wheel { delta_y },
                CenterWindowEvent::FilesDropped(paths) => CenterEvent::FilesDropped(paths),
                CenterWindowEvent::CharInput(ch) => CenterEvent::CharInput(ch),
                CenterWindowEvent::KeyDown { vk, shift } => CenterEvent::KeyDown { vk, shift },
                CenterWindowEvent::Closed => CenterEvent::Closed,
            })
            .collect()
    }

    fn wait_for_messages(&mut self, timeout_ms: u32) {
        if let Some(ref win) = self.window {
            win.wait_for_messages(timeout_ms);
        }
    }

    fn read_visual_prefs(&self) -> OsVisualPreferences {
        WindowsVisualPreferencesProvider.read_visual_preferences()
    }

    fn os_build(&self) -> &str {
        &self.os_build
    }

    fn send_ipc(&mut self, req: IpcRequest) -> Result<IpcResponse, CenterError> {
        if self.ipc.is_none() {
            self.ipc = connect_or_spawn_host(&mut self.host_spawn_attempted);
        }
        let Some(ref mut client) = self.ipc else {
            return handle_offline_ipc(req);
        };
        match client.request(req.clone()) {
            Ok(resp) => Ok(resp),
            Err(_) => {
                self.ipc = connect_or_spawn_host(&mut self.host_spawn_attempted);
                if let Some(ref mut retry) = self.ipc {
                    Ok(retry.request(req)?)
                } else {
                    handle_offline_ipc(req)
                }
            }
        }
    }

    fn copy_to_clipboard(&mut self, text: &str) -> Result<(), CenterError> {
        WindowsClipboard.set_text(text)?;
        Ok(())
    }

    fn pick_cursor_pack_folder(&mut self) -> Option<String> {
        let hwnd = self.window.as_ref().map_or(0, CenterWindow::raw_hwnd);
        deskr_platform_windows::shell_dialogs::pick_folder_dialog(hwnd, "Import cursor pack")
    }

    fn pick_cursor_file(&mut self) -> Option<String> {
        let hwnd = self.window.as_ref().map_or(0, CenterWindow::raw_hwnd);
        deskr_platform_windows::shell_dialogs::pick_open_file_dialog(
            hwnd,
            "Choose cursor file",
            "Cursor files (*.cur;*.ani;*.svg)",
            "*.cur;*.ani;*.svg",
        )
    }

    fn pick_theme_bundle_file(&mut self) -> Option<String> {
        let hwnd = self.window.as_ref().map_or(0, CenterWindow::raw_hwnd);
        deskr_platform_windows::shell_dialogs::pick_open_file_dialog(
            hwnd,
            "Import .deskrtheme bundle",
            "deskr theme (*.deskrtheme)",
            "*.deskrtheme",
        )
    }

    fn pick_wallpaper_files(&mut self) -> Vec<String> {
        let hwnd = self.window.as_ref().map_or(0, CenterWindow::raw_hwnd);
        deskr_platform_windows::shell_dialogs::pick_open_files_dialog(
            hwnd,
            "Choose wallpaper images",
            "Images (*.png;*.jpg;*.jpeg;*.bmp;*.webp)",
            "*.png;*.jpg;*.jpeg;*.bmp;*.webp",
        )
    }

    fn pick_ics_file(&mut self) -> Option<String> {
        let hwnd = self.window.as_ref().map_or(0, CenterWindow::raw_hwnd);
        deskr_platform_windows::shell_dialogs::pick_open_file_dialog(
            hwnd,
            "Import .ics calendar",
            "iCalendar (*.ics)",
            "*.ics",
        )
    }

    fn load_image_thumbnail(
        &mut self,
        path: &Path,
        width_px: u32,
        height_px: u32,
    ) -> Option<BitmapId> {
        self.thumbs
            .load_image_thumbnail(&mut self.renderer, path, width_px, height_px)
    }

    fn load_cursor_preview(
        &mut self,
        pack_id: &str,
        role: CursorRole,
        size_px: u32,
    ) -> Option<BitmapId> {
        let accent = self.read_visual_prefs().accent_rgb;
        self.thumbs.load_cursor_preview(
            &mut self.renderer,
            &self.cursors_dir,
            accent,
            pack_id,
            role,
            size_px,
        )
    }

    fn check_for_updates(
        &mut self,
        opt_in: bool,
        current_version: &str,
    ) -> Result<VerifiedUpdateOutcome, CenterError> {
        let packaged = deskr_platform_windows::package_identity::is_store_packaged();
        check_signed_release_store_aware(
            &WindowsUpdateClient,
            packaged,
            opt_in,
            current_version,
            None,
            None,
        )
        .map_err(CenterError::Platform)
    }
}

fn handle_offline_ipc(req: IpcRequest) -> Result<IpcResponse, CenterError> {
    handle_offline_ipc_at(req, &resolve_storage_paths().config_toml)
}

pub(crate) fn handle_offline_ipc_at(
    req: IpcRequest,
    config_path: &Path,
) -> Result<IpcResponse, CenterError> {
    match req {
        IpcRequest::GetConfig => {
            let cfg = read_config_or_default(config_path);
            Ok(IpcResponse::Config(Box::new(cfg)))
        }
        IpcRequest::ApplyFirstRunPreset {
            theme_mode, locale, ..
        } => {
            let mut cfg = read_config_or_default(config_path);
            cfg.general.locale = locale;
            cfg.general.first_run_completed = true;
            cfg.appearance.theme_mode = theme_mode;
            write_config_atomic(&cfg, config_path)?;
            Ok(IpcResponse::Ack)
        }
        IpcRequest::UpdateConfig(cfg) => {
            write_config_atomic(&cfg, config_path)?;
            Ok(IpcResponse::Ack)
        }
        _ => Err(CenterError::Ipc(IpcError::Io(std::io::Error::new(
            std::io::ErrorKind::NotConnected,
            "host process is not running",
        )))),
    }
}

fn read_config_or_default(path: &Path) -> Config {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| Config::parse_and_validate(&raw).ok())
        .unwrap_or_default()
}

fn write_config_atomic(cfg: &Config, path: &Path) -> Result<(), CenterError> {
    let text = cfg.to_toml_string().map_err(|e| {
        CenterError::Ipc(IpcError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            e.to_string(),
        )))
    })?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| CenterError::Ipc(IpcError::Io(e)))?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text.as_bytes()).map_err(|e| CenterError::Ipc(IpcError::Io(e)))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| CenterError::Ipc(IpcError::Io(e)))
}

/// Launches the Windows `--center` Control Center window and exits cleanly when closed.
pub fn run_center_window(tab: Option<&str>, box_id: Option<u64>) -> anyhow::Result<()> {
    if crate::center_launcher::try_handoff_to_tauri_center(tab, box_id) {
        return Ok(());
    }
    let nav = match tab {
        Some("boxes") => Some(CenterNavTab::Boxes),
        Some("wallpapers") => Some(CenterNavTab::Wallpapers),
        Some("themes") => Some(CenterNavTab::Themes),
        Some("widgets") => Some(CenterNavTab::Widgets),
        Some("cursors") => Some(CenterNavTab::Cursors),
        Some("settings") => Some(CenterNavTab::Settings),
        _ => None,
    };
    let target = CenterLaunchTarget {
        nav,
        box_id: box_id.map(BoxId),
    };
    let mut bridge = WindowsCenterBridge::new();
    run_with_bridge_target(&mut bridge, target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::ThemeMode;

    #[test]
    fn offline_center_wizard_persists_config_and_live_requests_fail_not_connected() {
        let dir = std::env::temp_dir().join(format!("deskr_center_offline_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cfg_path = dir.join("config.toml");

        let resp = handle_offline_ipc_at(
            IpcRequest::ApplyFirstRunPreset {
                auto_organize: true,
                theme_mode: ThemeMode::Dark,
                locale: "ar".into(),
            },
            &cfg_path,
        )
        .expect("preset");
        assert_eq!(resp, IpcResponse::Ack);

        let IpcResponse::Config(loaded) =
            handle_offline_ipc_at(IpcRequest::GetConfig, &cfg_path).expect("get config")
        else {
            panic!("expected Config response");
        };
        assert!(loaded.general.first_run_completed);
        assert_eq!(loaded.general.locale, "ar");
        assert_eq!(loaded.appearance.theme_mode, ThemeMode::Dark);

        let err = handle_offline_ipc_at(IpcRequest::ListBoxes, &cfg_path)
            .expect_err("live request must fail when host offline");
        assert!(matches!(err, CenterError::Ipc(_)));

        let _ = fs::remove_dir_all(&dir);
    }
}
