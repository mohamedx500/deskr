//! Windows platform backend for `deskr`.
//!
//! This crate is the exclusive boundary for Win32, COM, and WinRT integration.
//! Every `unsafe` block documents invariants with an adjacent `// SAFETY:` comment
//! behind a safe wrapper API, and every `SetWinEventHook` call strictly specifies
//! `WINEVENT_OUTOFCONTEXT`.

#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod autostart_msix;
#[cfg(windows)]
mod autostart_reg;
#[cfg(windows)]
pub mod backdrop_window;
#[cfg(windows)]
pub mod catalog_winhttp;
#[cfg(windows)]
pub mod center_window;
#[cfg(windows)]
mod center_window_drop;
#[cfg(windows)]
pub mod clipboard;
#[cfg(windows)]
pub mod console;
#[cfg(windows)]
pub mod context_menu;
#[cfg(windows)]
mod context_menu_popup;
#[cfg(windows)]
pub mod crash_dump;
#[cfg(windows)]
pub mod cursor_manager;
#[cfg(windows)]
pub mod cursor_overlay;
#[cfg(windows)]
pub mod desktop_attach;
#[cfg(windows)]
pub mod desktop_hierarchy;
#[cfg(windows)]
pub mod desktop_manager;
#[cfg(windows)]
pub mod desktop_session;
#[cfg(windows)]
pub mod desktop_surface;
#[cfg(windows)]
pub mod desktop_window;
#[cfg(windows)]
mod desktop_window_create;
#[cfg(windows)]
mod desktop_window_overlay;
#[cfg(windows)]
mod desktop_window_pointer;
#[cfg(windows)]
mod desktop_window_pump;
#[cfg(windows)]
pub mod desktop_window_state;
#[cfg(windows)]
pub mod desktop_zorder;
#[cfg(windows)]
pub mod elevation;
#[cfg(windows)]
pub mod file_watcher;
#[cfg(windows)]
pub mod filesystem;
#[cfg(windows)]
pub mod hotkeys;
#[cfg(windows)]
pub mod icon_extract;
#[cfg(windows)]
pub mod icon_visibility;
#[cfg(windows)]
pub mod ipc_client;
#[cfg(windows)]
pub mod ipc_server;
#[cfg(windows)]
mod ipc_slot;
#[cfg(windows)]
pub mod journal_lock;
#[cfg(windows)]
pub mod journal_store;
#[cfg(windows)]
pub mod layered_dib;
#[cfg(windows)]
mod lifecycle_classify;
#[cfg(windows)]
mod lifecycle_hooks;
#[cfg(windows)]
pub mod lifecycle_monitor;
#[cfg(windows)]
pub mod live_wallpaper_engine;
#[cfg(windows)]
mod live_wallpaper_host;
#[cfg(windows)]
mod live_wallpaper_mf;
#[cfg(windows)]
mod live_wallpaper_mf_blit;
#[cfg(windows)]
mod live_wallpaper_mf_setup;
#[cfg(windows)]
mod live_wallpaper_window;
#[cfg(windows)]
pub mod monitor_topology;
#[cfg(windows)]
mod notify_parse;
#[cfg(windows)]
mod ole_data_object;
#[cfg(windows)]
pub mod ole_drag_drop;
#[cfg(windows)]
mod ole_drag_image;
#[cfg(windows)]
mod ole_drop_target;
#[cfg(windows)]
pub mod package_identity;
#[cfg(windows)]
pub mod personalization_manager;
#[cfg(windows)]
pub mod personalization_os_theme;
#[cfg(windows)]
pub mod preview_thumbs;
#[cfg(windows)]
pub mod process_io;
#[cfg(windows)]
pub mod process_metrics;
#[cfg(windows)]
mod raw_input_coord;
#[cfg(windows)]
pub(crate) mod reg_hkcu;
#[cfg(windows)]
pub mod security;
#[cfg(windows)]
pub mod shell_context_menu;
#[cfg(windows)]
mod shell_context_menu_sparse;
#[cfg(windows)]
pub mod shell_desktop_view;
#[cfg(windows)]
pub mod shell_dialogs;
#[cfg(windows)]
pub mod shell_ops;
#[cfg(windows)]
pub mod shell_watcher;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod tray_icon;
#[cfg(windows)]
pub mod uia_provider;
#[cfg(windows)]
pub mod update_cng;
#[cfg(windows)]
pub mod update_github_api;
#[cfg(windows)]
pub mod update_install;
#[cfg(all(windows, test))]
mod update_install_tests;
#[cfg(windows)]
pub mod update_sha256sums;
#[cfg(windows)]
pub mod update_winhttp;
#[cfg(windows)]
mod update_winhttp_raw;
#[cfg(windows)]
pub mod visual_prefs;
#[cfg(windows)]
pub mod wallpaper_accent;
#[cfg(windows)]
pub mod wallpaper_cover;
#[cfg(windows)]
pub mod wallpaper_manager;
#[cfg(windows)]
pub mod wallpaper_pause_probe;
#[cfg(windows)]
pub mod wallpaper_query;
#[cfg(windows)]
mod wallpaper_stage;
#[cfg(windows)]
pub mod webview2_probe;
#[cfg(windows)]
pub mod wic_preblur;
#[cfg(windows)]
mod wic_preblur_io;
#[cfg(all(windows, test))]
mod wic_preblur_tests;
#[cfg(windows)]
mod win32_raii;
#[cfg(windows)]
pub mod xaml_styler_host;
#[cfg(windows)]
mod xaml_styler_io;
#[cfg(windows)]
mod xaml_styler_pipe;
#[cfg(windows)]
mod xaml_styler_proc;
#[cfg(windows)]
mod xaml_styler_sync;
#[cfg(windows)]
mod xaml_styler_worker;

use deskr_core::BoxId;
use deskr_core::brand::PRODUCT_NAME;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{DesktopHierarchyInfo, DesktopHost, DesktopIconState, PlatformError};

#[cfg(windows)]
pub use file_watcher::{WindowsDirectoryWatchHandle, WindowsFileWatcher};
#[cfg(windows)]
pub use filesystem::WindowsFilesystem;

/// Windows desktop host adapter implementing hierarchy detection and reversible icon control.
#[derive(Debug, Default)]
pub struct WindowsDesktopHost;

/// Backward-compatible alias for [`WindowsDesktopHost`].
pub type WindowsPlatformStub = WindowsDesktopHost;

impl WindowsDesktopHost {
    /// Returns the expected Windows named-pipe endpoint prefix for diagnostics.
    #[must_use]
    pub fn pipe_endpoint(&self, sid: &str) -> String {
        deskr_core::brand::pipe_name(sid, PROTOCOL_VERSION)
    }

    /// Returns the product identifier bound to this platform adapter.
    #[must_use]
    pub const fn product_name(&self) -> &'static str {
        PRODUCT_NAME
    }
}

impl DesktopHost for WindowsDesktopHost {
    fn backend_name(&self) -> &'static str {
        "windows-win32"
    }

    fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
        Ok(())
    }

    #[cfg(windows)]
    fn detect_desktop_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError> {
        desktop_hierarchy::detect_desktop_hierarchy()
    }

    #[cfg(windows)]
    fn desktop_icon_state(&self) -> Result<DesktopIconState, PlatformError> {
        icon_visibility::read_desktop_icon_state()
    }

    #[cfg(windows)]
    fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        icon_visibility::set_desktop_icons_visible(visible)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_host_formats_pipe_and_registers_box() {
        let mut host = WindowsDesktopHost;
        assert_eq!(host.backend_name(), "windows-win32");
        assert_eq!(host.product_name(), "deskr");
        assert_eq!(
            host.pipe_endpoint("S-1-5-21-1"),
            r"\\.\pipe\deskr-S-1-5-21-1-v1"
        );
        assert!(host.register_box_surface(BoxId(7)).is_ok());
    }
}
