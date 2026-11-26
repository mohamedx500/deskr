//! Live OS visual, accessibility, and display refresh probes for Windows 10/11.

use deskr_platform::{OsVisualPreferences, VisualPreferencesProvider};
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::Graphics::Dwm::DwmGetColorizationColor;
use windows::Win32::Graphics::Gdi::{
    COLOR_HIGHLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, DEVMODEW, ENUM_CURRENT_SETTINGS,
    EnumDisplaySettingsW, GetSysColor,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    SystemParametersInfoW,
};
use windows_core::{BOOL, PCWSTR, w};

/// Queries live Windows visual, accessibility, and display refresh preferences.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsVisualPreferencesProvider;

impl VisualPreferencesProvider for WindowsVisualPreferencesProvider {
    fn read_visual_preferences(&self) -> OsVisualPreferences {
        let ui_settings = UISettings::new().ok();
        let reduce_animations = read_reduce_animations(ui_settings.as_ref());
        let (high_contrast, hc_bg_rgb, hc_text_rgb, hc_highlight_rgb) = read_high_contrast();
        let dark_mode = read_dark_mode();
        let transparency_enabled = read_transparency_enabled();
        let accent_rgb = read_accent_rgb(ui_settings.as_ref());
        let text_scale_factor = read_text_scale_factor(ui_settings.as_ref());
        let display_refresh_hz = read_display_refresh_hz();

        OsVisualPreferences {
            reduce_animations,
            transparency_enabled,
            high_contrast,
            dark_mode,
            accent_rgb,
            hc_text_rgb,
            hc_bg_rgb,
            hc_highlight_rgb,
            text_scale_factor,
            display_refresh_hz,
        }
    }
}

fn read_reduce_animations(ui: Option<&UISettings>) -> bool {
    let mut anim_enabled = BOOL(1);
    // SAFETY: `anim_enabled` is a valid `BOOL` out buffer for `SPI_GETCLIENTAREAANIMATION`.
    let spi_ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut anim_enabled).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    if spi_ok {
        return !anim_enabled.as_bool();
    }
    if let Some(settings) = ui
        && let Ok(enabled) = settings.AnimationsEnabled()
    {
        return !enabled;
    }
    false
}

fn read_high_contrast() -> (bool, u32, u32, u32) {
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: `hc` has `cbSize` initialized to `size_of::<HIGHCONTRASTW>()` for `SPI_GETHIGHCONTRAST`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&raw mut hc).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    let enabled = ok && (hc.dwFlags & HCF_HIGHCONTRASTON).0 != 0;
    let bg = colorref_to_rgb(sys_color(COLOR_WINDOW));
    let fg = colorref_to_rgb(sys_color(COLOR_WINDOWTEXT));
    let hi = colorref_to_rgb(sys_color(COLOR_HIGHLIGHT));
    (enabled, bg, fg, hi)
}

fn sys_color(index: windows::Win32::Graphics::Gdi::SYS_COLOR_INDEX) -> u32 {
    // SAFETY: `GetSysColor` takes a standard `COLOR_*` index and has no pointer preconditions.
    unsafe { GetSysColor(index) }
}

const fn colorref_to_rgb(colorref: u32) -> u32 {
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

fn read_dark_mode() -> bool {
    read_hkcu_dword(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("AppsUseLightTheme"),
    )
    .is_some_and(|v| v == 0)
}

fn read_transparency_enabled() -> bool {
    read_hkcu_dword(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
        w!("EnableTransparency"),
    )
    .is_none_or(|v| v != 0)
}

fn read_accent_rgb(ui: Option<&UISettings>) -> u32 {
    if let Some(settings) = ui
        && let Ok(c) = settings.GetColorValue(UIColorType::Accent)
    {
        return (u32::from(c.R) << 16) | (u32::from(c.G) << 8) | u32::from(c.B);
    }
    let mut argb = 0u32;
    let mut opaque = BOOL(0);
    // SAFETY: `argb` and `opaque` are writable stack outputs for `DwmGetColorizationColor`.
    if unsafe { DwmGetColorizationColor(&raw mut argb, &raw mut opaque) }.is_ok() {
        return argb & 0x00FF_FFFF;
    }
    0x0078D4
}

fn read_text_scale_factor(ui: Option<&UISettings>) -> f32 {
    if let Some(settings) = ui
        && let Ok(scale) = settings.TextScaleFactor()
        && scale.is_finite()
    {
        return (scale as f32).clamp(1.0, 2.25);
    }
    if let Some(pct) = read_hkcu_dword(
        w!(r"Software\Microsoft\Accessibility"),
        w!("TextScaleFactor"),
    ) {
        return (pct as f32 / 100.0).clamp(1.0, 2.25);
    }
    1.0
}

fn read_display_refresh_hz() -> u32 {
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: `mode.dmSize` is initialized before calling `EnumDisplaySettingsW`.
    let ok = unsafe { EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &raw mut mode) }.as_bool();
    if ok && mode.dmDisplayFrequency >= 24 {
        mode.dmDisplayFrequency.clamp(60, 240)
    } else {
        60
    }
}

fn read_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    let mut out = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: `subkey` and `value_name` are static NUL-terminated UTF-16 strings; `out` is a writable `u32`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value_name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut out).cast()),
            Some(&raw mut size),
        )
    };
    if status.is_ok() { Some(out) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_visual_prefs_probe_returns_sane_ranges() {
        let prefs = WindowsVisualPreferencesProvider.read_visual_preferences();
        assert!((1.0..=2.25).contains(&prefs.text_scale_factor));
        assert!((60..=240).contains(&prefs.display_refresh_hz));
        assert!(prefs.accent_rgb <= 0x00FF_FFFF);
    }
}
