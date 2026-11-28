//! Design tokens on a 4 px spacing grid with light, dark, and high-contrast palettes.

use deskr_core::ThemeTokens;

/// Straight sRGBA 8-bit color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`).
    pub a: u8,
}

impl Color {
    /// Fully transparent black.
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);

    /// Constructs a color from red, green, blue, and alpha channels.
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Constructs an opaque color from red, green, and blue channels.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    /// Constructs a color from a `0xRRGGBB` integer and explicit alpha.
    #[must_use]
    pub const fn from_rgb_u32(rgb: u32, a: u8) -> Self {
        let r = ((rgb >> 16) & 0xFF) as u8;
        let g = ((rgb >> 8) & 0xFF) as u8;
        let b = (rgb & 0xFF) as u8;
        Self { r, g, b, a }
    }

    /// Returns normalized floating-point `[r, g, b, a]` in `0.0..=1.0`.
    #[must_use]
    pub fn to_f32_rgba(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }

    /// Converts to premultiplied 8-bit `[r, g, b, a]`.
    #[must_use]
    pub const fn to_premultiplied_rgba(self) -> [u8; 4] {
        let a = self.a as u16;
        let pr = ((self.r as u16 * a) / 255) as u8;
        let pg = ((self.g as u16 * a) / 255) as u8;
        let pb = ((self.b as u16 * a) / 255) as u8;
        [pr, pg, pb, self.a]
    }

    /// Converts to premultiplied 8-bit `[b, g, r, a]` matching Win32 GDI/DXGI `BGRA8`.
    #[must_use]
    pub const fn to_premultiplied_bgra(self) -> [u8; 4] {
        let [pr, pg, pb, pa] = self.to_premultiplied_rgba();
        [pb, pg, pr, pa]
    }
}

/// Standard corner radius scale (4 / 8 / 12 / full pill).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RadiusScale {
    /// Small radius (`4.0` DIPs).
    pub sm: f32,
    /// Medium radius (`8.0` DIPs).
    pub md: f32,
    /// Large radius (`12.0` DIPs).
    pub lg: f32,
    /// Full capsule/pill radius (`9999.0` DIPs).
    pub full: f32,
}

impl Default for RadiusScale {
    fn default() -> Self {
        Self {
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
            full: 9999.0,
        }
    }
}

/// Elevation levels for surfaces, cards, and floating overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ElevationLevel {
    /// Base desktop box container.
    #[default]
    Surface,
    /// Elevated inner tile or card.
    Card,
    /// Floating overlay surface.
    Overlay,
}

/// Complete semantic token bundle for UI rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct DesignTokens {
    /// Base spacing grid unit (`4.0` DIPs).
    pub grid_unit: f32,
    /// Corner radius scale.
    pub radii: RadiusScale,
    /// Primary system font family.
    pub font_family: String,
    /// Configured box title font size in DIPs (`8.0..=32.0`).
    pub title_font_size_dip: f32,
    /// Translucent box background fill.
    pub surface_bg: Color,
    /// Inner tile or tab card fill.
    pub card_bg: Color,
    /// Subtle 1 DIP border stroke.
    pub border_subtle: Color,
    /// Primary high-legibility foreground text.
    pub text_primary: Color,
    /// Secondary muted text.
    pub text_secondary: Color,
    /// Single system/theme accent color.
    pub accent: Color,
    /// Hover card/tile background fill.
    pub hover_bg: Color,
    /// Selected item/pill tint fill.
    pub selected_bg: Color,
    /// Subtle scrollbar track color.
    pub scrollbar_track: Color,
    /// Scrollbar thumb color.
    pub scrollbar_thumb: Color,
    /// Dimmed/warning foreground for missing items or banners.
    pub warning_fg: Color,
    /// Accessibility text scale multiplier (`1.0..=2.25`).
    pub text_scale: f32,
    /// Whether translucent/frosted surfaces are permitted by OS + config.
    pub allow_transparency: bool,
    /// Active high-contrast override state.
    pub high_contrast: bool,
    /// Right-to-left layout flag.
    pub rtl: bool,
}

impl DesignTokens {
    /// Dark Fluent-adjacent desktop palette.
    #[must_use]
    pub fn dark(accent: Color, rtl: bool) -> Self {
        let mut tokens = Self {
            grid_unit: 4.0,
            radii: RadiusScale::default(),
            font_family: "Segoe UI Variable".to_owned(),
            title_font_size_dip: 13.0,
            surface_bg: Color::rgba(24, 26, 32, 208),
            card_bg: Color::rgba(38, 42, 52, 210),
            border_subtle: Color::rgba(255, 255, 255, 42),
            text_primary: Color::rgba(246, 248, 252, 255),
            text_secondary: Color::rgba(190, 198, 212, 235),
            accent,
            hover_bg: Color::rgba(255, 255, 255, 24),
            selected_bg: Color::rgba(accent.r, accent.g, accent.b, 72),
            scrollbar_track: Color::rgba(255, 255, 255, 16),
            scrollbar_thumb: Color::rgba(255, 255, 255, 96),
            warning_fg: Color::rgba(250, 196, 86, 255),
            text_scale: 1.0,
            allow_transparency: true,
            high_contrast: false,
            rtl,
        };
        crate::tokens_contrast::resolve_contrast_safe_tokens(&mut tokens);
        tokens
    }

    /// Light Fluent-adjacent desktop palette.
    #[must_use]
    pub fn light(accent: Color, rtl: bool) -> Self {
        let mut tokens = Self {
            grid_unit: 4.0,
            radii: RadiusScale::default(),
            font_family: "Segoe UI Variable".to_owned(),
            title_font_size_dip: 13.0,
            surface_bg: Color::rgba(248, 249, 252, 224),
            card_bg: Color::rgba(255, 255, 255, 236),
            border_subtle: Color::rgba(18, 22, 28, 36),
            text_primary: Color::rgba(22, 24, 29, 255),
            text_secondary: Color::rgba(76, 82, 94, 245),
            accent,
            hover_bg: Color::rgba(18, 22, 28, 18),
            selected_bg: Color::rgba(accent.r, accent.g, accent.b, 56),
            scrollbar_track: Color::rgba(18, 22, 28, 14),
            scrollbar_thumb: Color::rgba(18, 22, 28, 84),
            warning_fg: Color::rgba(138, 60, 0, 255),
            text_scale: 1.0,
            allow_transparency: true,
            high_contrast: false,
            rtl,
        };
        crate::tokens_contrast::resolve_contrast_safe_tokens(&mut tokens);
        tokens
    }

    /// High-contrast accessibility palette (>= 4.5:1 foreground contrast).
    #[must_use]
    pub fn high_contrast(accent: Color, rtl: bool) -> Self {
        let mut tokens = Self {
            grid_unit: 4.0,
            radii: RadiusScale::default(),
            font_family: "Segoe UI Variable".to_owned(),
            title_font_size_dip: 13.0,
            surface_bg: Color::rgb(0, 0, 0),
            card_bg: Color::rgb(16, 16, 16),
            border_subtle: Color::rgb(255, 255, 255),
            text_primary: Color::rgb(255, 255, 255),
            text_secondary: Color::rgb(255, 255, 0),
            accent,
            hover_bg: Color::rgb(32, 32, 32),
            selected_bg: Color::rgba(accent.r, accent.g, accent.b, 140),
            scrollbar_track: Color::rgb(16, 16, 16),
            scrollbar_thumb: Color::rgb(255, 255, 255),
            warning_fg: Color::rgb(255, 255, 0),
            text_scale: 1.0,
            allow_transparency: false,
            high_contrast: true,
            rtl,
        };
        crate::tokens_contrast::resolve_contrast_safe_tokens(&mut tokens);
        tokens
    }
}

impl From<&ThemeTokens> for DesignTokens {
    fn from(theme: &ThemeTokens) -> Self {
        let accent = Color::from_rgb_u32(theme.accent_rgb, 255);
        Self::dark(accent, theme.rtl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_premultiplied_conversion_is_exact() {
        let c = Color::rgba(200, 100, 50, 128);
        let premul = c.to_premultiplied_rgba();
        assert_eq!(premul[3], 128);
        assert_eq!(premul[0], 100);
        let bgra = c.to_premultiplied_bgra();
        assert_eq!(bgra, [premul[2], premul[1], premul[0], 128]);
    }

    #[test]
    fn theme_tokens_convert_to_4px_grid_design_tokens() {
        let theme = ThemeTokens {
            rtl: true,
            accent_rgb: 0x0078D4,
        };
        let tokens = DesignTokens::from(&theme);
        assert_eq!(tokens.grid_unit, 4.0);
        assert_eq!(tokens.radii.lg, 12.0);
        assert!(tokens.rtl);
        assert_eq!(tokens.accent, Color::rgb(0x00, 0x78, 0xD4));
        assert!(!DesignTokens::light(tokens.accent, false).high_contrast);
        assert!(DesignTokens::high_contrast(tokens.accent, false).high_contrast);
    }
}
