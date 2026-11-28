//! OS-aware [`DesignTokens`] resolution (Dark/Light/HighContrast, accent, Win10/11 font, contrast).

use deskr_core::ThemeMode;
use deskr_core::config::AppearanceConfig;

use crate::tokens::{Color, DesignTokens};

/// Pure visual preference snapshot passed into [`DesignTokens::resolve`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsVisualSnapshot {
    /// Whether OS high-contrast mode is active.
    pub high_contrast: bool,
    /// Whether OS dark mode is active.
    pub dark_mode: bool,
    /// Whether OS transparency effects are enabled.
    pub transparency_enabled: bool,
    /// OS system accent color (`0xRRGGBB`).
    pub accent_rgb: u32,
    /// OS high-contrast background (`0xRRGGBB`).
    pub hc_bg_rgb: u32,
    /// OS high-contrast foreground text (`0xRRGGBB`).
    pub hc_text_rgb: u32,
    /// OS high-contrast highlight color (`0xRRGGBB`).
    pub hc_highlight_rgb: u32,
    /// OS accessibility text scale multiplier (`1.0..=2.25`).
    pub text_scale_factor: f32,
}

impl Default for OsVisualSnapshot {
    fn default() -> Self {
        Self {
            high_contrast: false,
            dark_mode: true,
            transparency_enabled: true,
            accent_rgb: 0x0078D4,
            hc_bg_rgb: 0x000000,
            hc_text_rgb: 0xFFFFFF,
            hc_highlight_rgb: 0x1AEBFF,
            text_scale_factor: 1.0,
        }
    }
}

impl DesignTokens {
    /// Resolves complete design tokens from user `appearance`, live `os` prefs, and `os_build`.
    #[must_use]
    pub fn resolve(
        appearance: &AppearanceConfig,
        os: &OsVisualSnapshot,
        os_build: &str,
        rtl: bool,
    ) -> Self {
        let accent_rgb = if appearance.use_system_accent {
            os.accent_rgb
        } else {
            appearance.custom_accent_rgb
        };
        let accent = Color::from_rgb_u32(accent_rgb, 255);

        let mut tokens = match effective_theme(appearance.theme_mode, os) {
            ResolvedTheme::HighContrast => resolve_hc_tokens(accent, os, rtl),
            ResolvedTheme::Light => Self::light(accent, rtl),
            ResolvedTheme::Dark => Self::dark(accent, rtl),
        };

        tokens.font_family = select_system_font(&appearance.title_font_family, os_build);
        tokens.title_font_size_dip = if appearance.title_font_size_dip.is_finite() {
            appearance.title_font_size_dip.clamp(8.0, 32.0)
        } else {
            13.0
        };
        tokens.text_scale = if os.text_scale_factor.is_finite() {
            os.text_scale_factor.clamp(1.0, 2.25)
        } else {
            1.0
        };

        let allow_transparency = os.transparency_enabled
            && appearance.respect_transparency_effects
            && !tokens.high_contrast;
        tokens.allow_transparency = allow_transparency;
        if !allow_transparency {
            tokens.surface_bg.a = 255;
            tokens.card_bg.a = 255;
        }
        crate::tokens_contrast::resolve_contrast_safe_tokens(&mut tokens);
        tokens
    }
}

#[derive(Clone, Copy)]
enum ResolvedTheme {
    Light,
    Dark,
    HighContrast,
}

fn effective_theme(mode: ThemeMode, os: &OsVisualSnapshot) -> ResolvedTheme {
    match mode {
        ThemeMode::HighContrast => ResolvedTheme::HighContrast,
        ThemeMode::Light => ResolvedTheme::Light,
        ThemeMode::Dark => ResolvedTheme::Dark,
        ThemeMode::System => {
            if os.high_contrast {
                ResolvedTheme::HighContrast
            } else if os.dark_mode {
                ResolvedTheme::Dark
            } else {
                ResolvedTheme::Light
            }
        }
    }
}

fn resolve_hc_tokens(fallback_accent: Color, os: &OsVisualSnapshot, rtl: bool) -> DesignTokens {
    let mut tokens = DesignTokens::high_contrast(fallback_accent, rtl);
    if os.high_contrast {
        let bg = Color::from_rgb_u32(os.hc_bg_rgb, 255);
        let fg = Color::from_rgb_u32(os.hc_text_rgb, 255);
        if contrast_ratio(fg, bg) >= 4.5 {
            let dark_fg = contrast_ratio(Color::rgb(0, 0, 0), bg)
                >= contrast_ratio(Color::rgb(255, 255, 255), bg);
            tokens.surface_bg = bg;
            tokens.card_bg = bg;
            tokens.text_primary = fg;
            tokens.border_subtle = fg;
            tokens.scrollbar_thumb = fg;
            tokens.scrollbar_track = bg;
            tokens.hover_bg = if dark_fg {
                Color::rgb(224, 224, 224)
            } else {
                Color::rgb(32, 32, 32)
            };
            tokens.text_secondary = if dark_fg { fg } else { Color::rgb(255, 255, 0) };
            tokens.warning_fg = tokens.text_secondary;
            let hi = Color::from_rgb_u32(os.hc_highlight_rgb, 255);
            if contrast_ratio(hi, bg) >= 4.5 {
                tokens.accent = hi;
            } else if contrast_ratio(tokens.accent, bg) < 4.5 {
                tokens.accent = fg;
            }
            tokens.selected_bg =
                Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 140);
        }
    }
    crate::tokens_contrast::resolve_contrast_safe_tokens(&mut tokens);
    tokens
}

/// Selects `"Segoe UI Variable"` on Windows 11 (`build >= 22000`) and `"Segoe UI"` on Windows 10,
/// unless the user explicitly customized `configured_font`.
#[must_use]
pub fn select_system_font(configured_font: &str, os_build: &str) -> String {
    let trimmed = configured_font.trim();
    if !trimmed.is_empty() && trimmed != "Segoe UI Variable" && trimmed != "Segoe UI" {
        return trimmed.to_owned();
    }
    if parse_windows_build_number(os_build).is_some_and(|b| b < 22000) {
        "Segoe UI".to_owned()
    } else {
        "Segoe UI Variable".to_owned()
    }
}

fn parse_windows_build_number(os_build: &str) -> Option<u32> {
    for part in os_build.split(|c: char| !c.is_ascii_digit()) {
        if part.len() >= 5
            && let Ok(num) = part.parse::<u32>()
        {
            return Some(num);
        }
    }
    None
}

/// WCAG 2.1 contrast ratio between two opaque sRGB colors (`1.0..=21.0`).
#[must_use]
pub fn contrast_ratio(a: Color, b: Color) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(c: Color) -> f32 {
    fn chan(v: u8) -> f32 {
        let s = f32::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * chan(c.r) + 0.7152 * chan(c.g) + 0.0722 * chan(c.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_dark_light_hc_contrast_transparency_and_win10_font() {
        let mut app = AppearanceConfig::default();
        let os_dark = OsVisualSnapshot::default();
        let dark = DesignTokens::resolve(&app, &os_dark, "Windows 11 26300", false);
        assert_eq!(dark.font_family, "Segoe UI Variable");
        assert!(contrast_ratio(dark.text_primary, Color::rgb(24, 26, 32)) >= 4.5);

        let win10_light = OsVisualSnapshot {
            dark_mode: false,
            transparency_enabled: false,
            text_scale_factor: 1.5,
            ..OsVisualSnapshot::default()
        };
        let light = DesignTokens::resolve(&app, &win10_light, "Windows 10 19045", true);
        assert_eq!(light.font_family, "Segoe UI");
        assert_eq!(light.surface_bg.a, 255);
        assert_eq!(light.card_bg.a, 255);
        assert!((light.text_scale - 1.5).abs() < 1e-4);
        assert!(light.rtl);

        app.theme_mode = ThemeMode::HighContrast;
        let hc = DesignTokens::resolve(&app, &os_dark, "Windows 11 26300", false);
        assert!(hc.high_contrast);
        assert!(contrast_ratio(hc.text_primary, hc.surface_bg) >= 4.5);
    }
}
