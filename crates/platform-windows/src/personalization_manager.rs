//! Documented user-mode Windows OS theme, accent, taskbar & desktop-icon personalization (`ADR-0010`).

use std::path::Path;

use deskr_core::{
    PersonalizationConfig, PersonalizationSnapshot, TaskbarAlignment, WallpaperThemeExtract,
};
use deskr_platform::{PersonalizationManager, PlatformError};
use windows::Win32::Foundation::LPARAM;
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::{PCWSTR, w};

use crate::personalization_os_theme::{
    PERS_SUBKEY, apply_os_accent_rgb, apply_os_theme_mode, broadcast_theme_and_shell_changes,
    capture_os_theme_snapshot, ensure_native_taskbar_visible, restore_os_theme_and_accent,
};
use crate::reg_hkcu::{
    create_key_write, delete_test_subkey, open_key_read, read_dword_val, read_string_val,
    write_dword_val, write_or_delete_dword, write_or_delete_str, write_string_val,
};
use crate::wallpaper_accent::extract_wallpaper_theme_wic;

const ADV_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const DESK_BAG_SUBKEY: &str = r"Software\Microsoft\Windows\Shell\Bags\1\Desktop";
const METRICS_SUBKEY: &str = r"Control Panel\Desktop\WindowMetrics";

/// Standard-user `HKCU`, `SHAppBarMessage`, and `Shell_TrayWnd` personalization manager.
#[derive(Debug, Clone)]
pub struct WindowsPersonalizationManager {
    test_subkey: Option<String>,
}

impl Default for WindowsPersonalizationManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsPersonalizationManager {
    /// Targets live per-user Windows Explorer/Personalize/DWM keys and `SHAppBarMessage`.
    #[must_use]
    pub fn new() -> Self {
        Self { test_subkey: None }
    }

    /// Targets an isolated `HKCU\Software\deskr_test_*` subkey without touching live Explorer (`RSK-06`).
    #[must_use]
    pub fn with_test_subkey(subkey: impl Into<String>) -> Self {
        Self {
            test_subkey: Some(subkey.into()),
        }
    }

    /// Removes temporary `Software\deskr_test_*` subkey created during isolated tests.
    pub fn cleanup_test_subkey(&self) {
        if let Some(ref sk) = self.test_subkey {
            delete_test_subkey(sk);
        }
    }

    fn key_for<'a>(&'a self, live: &'a str) -> &'a str {
        self.test_subkey.as_deref().unwrap_or(live)
    }

    fn read_auto_hide(&self) -> Result<Option<bool>, PlatformError> {
        if let Some(ref sk) = self.test_subkey {
            let Some(k) = open_key_read(sk)? else {
                return Ok(None);
            };
            return Ok(read_dword_val(k.0, "AutoHide")?.map(|v| v != 0));
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        // SAFETY: `ABM_GETSTATE` queries taskbar state flags without mutating OS state.
        let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &raw mut abd) } as u32;
        Ok(Some((state & ABS_AUTOHIDE) != 0))
    }

    fn write_auto_hide(&self, auto_hide: bool) -> Result<(), PlatformError> {
        if let Some(ref sk) = self.test_subkey {
            let k = create_key_write(sk)?;
            return write_dword_val(k.0, "AutoHide", u32::from(auto_hide));
        }
        let tray_hwnd =
            // SAFETY: Queries existing `Shell_TrayWnd` handle for `APPBARDATA.hWnd`.
            unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.unwrap_or_default();
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray_hwnd,
            lParam: LPARAM(if auto_hide {
                (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as isize
            } else {
                ABS_ALWAYSONTOP as isize
            }),
            ..Default::default()
        };
        // SAFETY: Documented user-mode `SHAppBarMessage(ABM_SETSTATE)` call (`ADR-0010`).
        let _ = unsafe { SHAppBarMessage(ABM_SETSTATE, &raw mut abd) };
        Ok(())
    }
}

impl PersonalizationManager for WindowsPersonalizationManager {
    fn capture_snapshot(&self) -> Result<PersonalizationSnapshot, PlatformError> {
        let original_taskbar_al = match open_key_read(self.key_for(ADV_SUBKEY))? {
            Some(k) => read_dword_val(k.0, "TaskbarAl")?,
            None => None,
        };
        let original_transparency = match open_key_read(self.key_for(PERS_SUBKEY))? {
            Some(k) => read_dword_val(k.0, "EnableTransparency")?,
            None => None,
        };
        let original_icon_size = match open_key_read(self.key_for(DESK_BAG_SUBKEY))? {
            Some(k) => read_dword_val(k.0, "IconSize")?,
            None => None,
        };
        let (original_icon_spacing, original_icon_v_spacing) =
            match open_key_read(self.key_for(METRICS_SUBKEY))? {
                Some(k) => (
                    read_string_val(k.0, "IconSpacing")?,
                    read_string_val(k.0, "IconVerticalSpacing")?,
                ),
                None => (None, None),
            };
        let mut snap = PersonalizationSnapshot {
            original_taskbar_al,
            original_auto_hide: self.read_auto_hide()?,
            original_transparency,
            original_icon_size,
            original_icon_spacing,
            original_icon_v_spacing,
            ..PersonalizationSnapshot::default()
        };
        capture_os_theme_snapshot(self.test_subkey.as_deref(), &mut snap)?;
        Ok(snap)
    }

    fn apply_personalization(&mut self, cfg: &PersonalizationConfig) -> Result<(), PlatformError> {
        let mut any_written = false;
        if let Some(align) = cfg.taskbar_alignment {
            let build = crate::security::current_windows_build_number();
            let supports_align = self.test_subkey.is_some()
                || build == 0
                || deskr_core::WindowsBuildCapabilities::from_build_number(build)
                    .supports_win11_taskbar_alignment;
            if supports_align {
                let k = create_key_write(self.key_for(ADV_SUBKEY))?;
                let v = match align {
                    TaskbarAlignment::Left => 0,
                    TaskbarAlignment::Center => 1,
                };
                write_dword_val(k.0, "TaskbarAl", v)?;
                any_written = true;
            }
        }
        if let Some(auto_hide) = cfg.taskbar_auto_hide {
            self.write_auto_hide(auto_hide)?;
            any_written = true;
        }
        if let Some(transp) = cfg.taskbar_transparency {
            let k = create_key_write(self.key_for(PERS_SUBKEY))?;
            write_dword_val(k.0, "EnableTransparency", u32::from(transp))?;
            any_written = true;
        }
        if let Some(icon_sz) = cfg.desktop_icon_size_px {
            let k = create_key_write(self.key_for(DESK_BAG_SUBKEY))?;
            write_dword_val(k.0, "IconSize", u32::from(icon_sz.clamp(16, 128)))?;
            any_written = true;
        }
        if let Some(spacing_px) = cfg.desktop_icon_spacing_px {
            let twips = (-15 * i32::from(spacing_px.clamp(48, 150))).to_string();
            let k = create_key_write(self.key_for(METRICS_SUBKEY))?;
            write_string_val(k.0, "IconSpacing", &twips, false)?;
            write_string_val(k.0, "IconVerticalSpacing", &twips, false)?;
            any_written = true;
        }
        if let Some(mode) = cfg.os_theme_mode {
            apply_os_theme_mode(self.test_subkey.as_deref(), mode)?;
            any_written = true;
        }
        if let Some(rgb) = cfg.os_accent_rgb {
            apply_os_accent_rgb(self.test_subkey.as_deref(), rgb)?;
            any_written = true;
        }
        if any_written && self.test_subkey.is_none() {
            broadcast_theme_and_shell_changes(cfg.os_accent_rgb);
        }
        Ok(())
    }

    fn restore_snapshot(
        &mut self,
        snapshot: &PersonalizationSnapshot,
    ) -> Result<(), PlatformError> {
        let tracked = snapshot.modified_fields_tracked;
        if !tracked || snapshot.modified_taskbar_al {
            let adv = create_key_write(self.key_for(ADV_SUBKEY))?;
            write_or_delete_dword(adv.0, "TaskbarAl", snapshot.original_taskbar_al)?;
        }
        if !tracked || snapshot.modified_transparency {
            let pers = create_key_write(self.key_for(PERS_SUBKEY))?;
            write_or_delete_dword(pers.0, "EnableTransparency", snapshot.original_transparency)?;
        }
        if !tracked || snapshot.modified_icon_size {
            let bag = create_key_write(self.key_for(DESK_BAG_SUBKEY))?;
            write_or_delete_dword(bag.0, "IconSize", snapshot.original_icon_size)?;
        }
        if !tracked || snapshot.modified_icon_spacing {
            let met = create_key_write(self.key_for(METRICS_SUBKEY))?;
            write_or_delete_str(
                met.0,
                "IconSpacing",
                snapshot.original_icon_spacing.as_deref(),
                false,
            )?;
            write_or_delete_str(
                met.0,
                "IconVerticalSpacing",
                snapshot.original_icon_v_spacing.as_deref(),
                false,
            )?;
        }
        if (!tracked || snapshot.modified_auto_hide)
            && let Some(orig_ah) = snapshot.original_auto_hide
        {
            self.write_auto_hide(orig_ah)?;
        } else if (!tracked || snapshot.modified_auto_hide)
            && let Some(ref sk) = self.test_subkey
        {
            let k = create_key_write(sk)?;
            write_or_delete_dword(k.0, "AutoHide", None)?;
        }
        restore_os_theme_and_accent(self.test_subkey.as_deref(), snapshot)?;
        if self.test_subkey.is_none() {
            if !tracked || snapshot.modified_taskbar_hidden {
                ensure_native_taskbar_visible();
            }
            broadcast_theme_and_shell_changes(None);
        }
        Ok(())
    }

    fn extract_wallpaper_theme(
        &self,
        image_path: &Path,
    ) -> Result<WallpaperThemeExtract, PlatformError> {
        extract_wallpaper_theme_wic(image_path)
    }
}
