//! OS visual accessibility and theme preference probes (`prompt.md` §2, §6).

/// Live OS visual, accessibility, and display refresh preferences.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OsVisualPreferences {
    /// OS "reduce animations" setting (`!SPI_GETCLIENTAREAANIMATION`).
    pub reduce_animations: bool,
    /// OS transparency effects toggle (`EnableTransparency != 0`).
    pub transparency_enabled: bool,
    /// OS high-contrast mode (`SPI_GETHIGHCONTRAST`).
    pub high_contrast: bool,
    /// OS dark mode for apps (`AppsUseLightTheme == 0`).
    pub dark_mode: bool,
    /// System accent color (`0xRRGGBB`).
    pub accent_rgb: u32,
    /// High-contrast text color (`0xRRGGBB`), when `high_contrast == true`.
    pub hc_text_rgb: u32,
    /// High-contrast background color (`0xRRGGBB`), when `high_contrast == true`.
    pub hc_bg_rgb: u32,
    /// High-contrast highlight/accent color (`0xRRGGBB`), when `high_contrast == true`.
    pub hc_highlight_rgb: u32,
    /// OS accessibility text scale factor (`1.0..=2.25`).
    pub text_scale_factor: f32,
    /// Primary display vertical refresh rate in Hz (`60..=240`).
    pub display_refresh_hz: u32,
}

impl Default for OsVisualPreferences {
    fn default() -> Self {
        Self {
            reduce_animations: false,
            transparency_enabled: true,
            high_contrast: false,
            dark_mode: true,
            accent_rgb: 0x0078D4,
            hc_text_rgb: 0xFFFFFF,
            hc_bg_rgb: 0x000000,
            hc_highlight_rgb: 0x1AEBFF,
            text_scale_factor: 1.0,
            display_refresh_hz: 60,
        }
    }
}

/// Queries live OS visual, accessibility, and display refresh preferences.
pub trait VisualPreferencesProvider {
    /// Reads the current OS visual preferences snapshot without polling.
    fn read_visual_preferences(&self) -> OsVisualPreferences;
}
