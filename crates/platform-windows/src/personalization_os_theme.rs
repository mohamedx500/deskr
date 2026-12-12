//! Windows 11 OS Theme/Accent HKCU mutations, broadcast notifications, and `Shell_TrayWnd` visibility.

use deskr_core::{
    PersonalizationSnapshot, ThemeMode, build_win11_accent_palette, encode_accent_palette_bytes,
};
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_SHOWNOACTIVATE,
    SendMessageTimeoutW, ShowWindowAsync, WM_SETTINGCHANGE,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::reg_hkcu::{
    create_key_write, open_key_read, read_binary_val, read_dword_val, write_dword_val,
    write_or_delete_binary, write_or_delete_dword,
};

pub(crate) const PERS_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
pub(crate) const DWM_SUBKEY: &str = r"Software\Microsoft\Windows\DWM";
pub(crate) const ACCENT_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent";
const WM_DWMCOLORIZATIONCOLORCHANGED: u32 = 0x0320;

/// Captures Windows Personalize, DWM, and Explorer Accent baseline keys into `snap`.
pub(crate) fn capture_os_theme_snapshot(
    test_subkey: Option<&str>,
    snap: &mut PersonalizationSnapshot,
) -> Result<(), PlatformError> {
    let pers_k = test_subkey.unwrap_or(PERS_SUBKEY);
    if let Some(k) = open_key_read(pers_k)? {
        snap.original_apps_light_theme = read_dword_val(k.0, "AppsUseLightTheme")?;
        snap.original_system_light_theme = read_dword_val(k.0, "SystemUsesLightTheme")?;
        snap.original_color_prevalence = read_dword_val(k.0, "ColorPrevalence")?;
    }
    let dwm_k = test_subkey.unwrap_or(DWM_SUBKEY);
    if let Some(k) = open_key_read(dwm_k)? {
        snap.original_dwm_accent_color = read_dword_val(k.0, "AccentColor")?;
        snap.original_dwm_colorization_color = read_dword_val(k.0, "ColorizationColor")?;
        snap.original_dwm_color_prevalence = read_dword_val(k.0, "ColorPrevalence")?;
    }
    let acc_k = test_subkey.unwrap_or(ACCENT_SUBKEY);
    if let Some(k) = open_key_read(acc_k)? {
        snap.original_accent_palette = read_binary_val(k.0, "AccentPalette")?;
        snap.original_start_color_menu = read_dword_val(k.0, "StartColorMenu")?;
        snap.original_accent_color_menu = read_dword_val(k.0, "AccentColorMenu")?;
    }
    Ok(())
}

/// Applies Windows Dark/Light mode (`AppsUseLightTheme`, `SystemUsesLightTheme`).
pub(crate) fn apply_os_theme_mode(
    test_subkey: Option<&str>,
    mode: ThemeMode,
) -> Result<(), PlatformError> {
    let light_val = match mode {
        ThemeMode::Light => 1u32,
        ThemeMode::Dark => 0u32,
        ThemeMode::System | ThemeMode::HighContrast => return Ok(()),
    };
    let k = create_key_write(test_subkey.unwrap_or(PERS_SUBKEY))?;
    write_dword_val(k.0, "AppsUseLightTheme", light_val)?;
    write_dword_val(k.0, "SystemUsesLightTheme", light_val)?;
    Ok(())
}

/// Applies Windows DWM Accent color and 32-byte 8-stop `Explorer\Accent\AccentPalette`.
pub(crate) fn apply_os_accent_rgb(
    test_subkey: Option<&str>,
    accent_rgb: u32,
) -> Result<(), PlatformError> {
    let r = (accent_rgb >> 16) & 0xFF;
    let g = (accent_rgb >> 8) & 0xFF;
    let b = accent_rgb & 0xFF;
    let abgr = 0xFF00_0000 | (b << 16) | (g << 8) | r;
    let argb_colorization = 0xC400_0000 | (r << 16) | (g << 8) | b;
    let stops = build_win11_accent_palette(accent_rgb);
    let palette_bytes = encode_accent_palette_bytes(&stops);

    let dwm = create_key_write(test_subkey.unwrap_or(DWM_SUBKEY))?;
    write_dword_val(dwm.0, "AccentColor", abgr)?;
    write_dword_val(dwm.0, "ColorizationColor", argb_colorization)?;
    write_dword_val(dwm.0, "ColorPrevalence", 1)?;

    let acc = create_key_write(test_subkey.unwrap_or(ACCENT_SUBKEY))?;
    write_or_delete_binary(acc.0, "AccentPalette", Some(&palette_bytes))?;
    write_dword_val(acc.0, "AccentColorMenu", abgr)?;
    write_dword_val(acc.0, "StartColorMenu", abgr)?;

    let pers = create_key_write(test_subkey.unwrap_or(PERS_SUBKEY))?;
    write_dword_val(pers.0, "ColorPrevalence", 1)?;
    Ok(())
}

/// Restores previously captured Windows Theme & Accent registry values.
pub(crate) fn restore_os_theme_and_accent(
    test_subkey: Option<&str>,
    snap: &PersonalizationSnapshot,
) -> Result<(), PlatformError> {
    let tracked = snap.modified_fields_tracked;
    if !tracked || snap.modified_os_theme {
        let pers = create_key_write(test_subkey.unwrap_or(PERS_SUBKEY))?;
        write_or_delete_dword(pers.0, "AppsUseLightTheme", snap.original_apps_light_theme)?;
        write_or_delete_dword(
            pers.0,
            "SystemUsesLightTheme",
            snap.original_system_light_theme,
        )?;
    }
    if !tracked || snap.modified_os_accent {
        let pers = create_key_write(test_subkey.unwrap_or(PERS_SUBKEY))?;
        write_or_delete_dword(pers.0, "ColorPrevalence", snap.original_color_prevalence)?;
        let dwm = create_key_write(test_subkey.unwrap_or(DWM_SUBKEY))?;
        write_or_delete_dword(dwm.0, "AccentColor", snap.original_dwm_accent_color)?;
        write_or_delete_dword(
            dwm.0,
            "ColorizationColor",
            snap.original_dwm_colorization_color,
        )?;
        write_or_delete_dword(dwm.0, "ColorPrevalence", snap.original_dwm_color_prevalence)?;
        let acc = create_key_write(test_subkey.unwrap_or(ACCENT_SUBKEY))?;
        write_or_delete_binary(
            acc.0,
            "AccentPalette",
            snap.original_accent_palette.as_deref(),
        )?;
        write_or_delete_dword(acc.0, "StartColorMenu", snap.original_start_color_menu)?;
        write_or_delete_dword(acc.0, "AccentColorMenu", snap.original_accent_color_menu)?;
    }
    Ok(())
}

/// Broadcasts `ImmersiveColorSet`, `TraySettings`, and optional DWM colorization asynchronously
/// off `--host`'s UI/IPC thread so slow top-level windows never stall preset switching.
pub(crate) fn broadcast_theme_and_shell_changes(accent_rgb: Option<u32>) {
    let _ = std::thread::Builder::new()
        .name("deskr-shell-bcast".to_owned())
        .spawn(move || {
            let mut res = 0usize;
            for topic in [w!("ImmersiveColorSet"), w!("TraySettings")] {
                // SAFETY: Non-blocking `SMTO_ABORTIFHUNG` broadcast notifies top-level apps & Shell.
                let _ = unsafe {
                    SendMessageTimeoutW(
                        HWND_BROADCAST,
                        WM_SETTINGCHANGE,
                        WPARAM(0),
                        LPARAM(topic.as_ptr() as isize),
                        SMTO_ABORTIFHUNG,
                        250,
                        Some(&raw mut res),
                    )
                };
            }
            if let Some(rgb) = accent_rgb {
                let argb = 0xFF00_0000 | (rgb & 0x00FF_FFFF);
                // SAFETY: Broadcasts documented `WM_DWMCOLORIZATIONCOLORCHANGED` with ARGB color.
                let _ = unsafe {
                    SendMessageTimeoutW(
                        HWND_BROADCAST,
                        WM_DWMCOLORIZATIONCOLORCHANGED,
                        WPARAM(argb as usize),
                        LPARAM(1),
                        SMTO_ABORTIFHUNG,
                        250,
                        Some(&raw mut res),
                    )
                };
            }
        });
}

/// Ensures Windows' native `Shell_TrayWnd` and `Shell_SecondaryTrayWnd` handles are visible.
///
/// Deskr NEVER hides native Windows taskbars; this recovery helper only calls `SW_SHOWNOACTIVATE`
/// to heal legacy journals or interrupted sessions.
pub fn ensure_native_taskbar_visible() {
    // SAFETY: Queries primary Explorer taskbar window without injecting or hooking Explorer.
    if let Ok(primary) = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }
        && !primary.0.is_null()
    {
        // SAFETY: Non-blocking asynchronous visibility restore on primary taskbar HWND.
        let _ = unsafe { ShowWindowAsync(primary, SW_SHOWNOACTIVATE) };
    }
    let mut secondary: Vec<HWND> = Vec::new();
    let ptr = (&raw mut secondary) as isize;
    // SAFETY: Enumerates top-level windows to collect `Shell_SecondaryTrayWnd` handles only.
    let _ = unsafe { EnumWindows(Some(collect_secondary_trays), LPARAM(ptr)) };
    for hwnd in secondary {
        // SAFETY: Non-blocking asynchronous visibility restore on secondary taskbar HWND.
        let _ = unsafe { ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE) };
    }
}

// SAFETY: `EnumWindows` callback inspecting class names and pushing matches to caller's `Vec<HWND>`.
unsafe extern "system" fn collect_secondary_trays(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    // SAFETY: Reads UTF-16 class name into stack buffer `buf`.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if len > 0 {
        let cls = String::from_utf16_lossy(&buf[..len]);
        if cls == "Shell_SecondaryTrayWnd" {
            let list = lparam.0 as *mut Vec<HWND>;
            if !list.is_null() {
                // SAFETY: `lparam` points to the live `Vec<HWND>` on caller's stack.
                unsafe { (*list).push(hwnd) };
            }
        }
    }
    BOOL(1)
}

#[cfg(test)]
#[path = "personalization_os_theme_tests.rs"]
mod tests;
