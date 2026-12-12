//! Phase 3 preset definitions for Taskbar Styler, Start Menu Styler, and Desktop Icons Styler.

use serde::{Deserialize, Serialize};

use crate::appearance::MAX_RGB_U32;
use crate::config_reload::val_err;
use crate::error::CoreError;

/// Taskbar visual style presets (zero DLL injection; `InitialSetting` keeps native Explorer untouched).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarStylePreset {
    /// Native Windows 11 Explorer taskbar (`Shell_TrayWnd`) untouched.
    #[default]
    InitialSetting,
    /// Clear full-width transparent taskbar.
    TransparentClear,
    /// Accent-tinted transparent taskbar.
    TransparentAccented,
    /// Dark translucent smoke taskbar.
    TransparentBlack,
    /// Light translucent frost taskbar.
    TransparentWhite,
    /// Clear frosted acrylic taskbar.
    AcrylicClear,
    /// Accent-tinted frosted acrylic taskbar.
    AcrylicAccented,
    /// Deep charcoal acrylic taskbar.
    AcrylicBlack,
    /// Bright porcelain acrylic taskbar.
    AcrylicWhite,
    /// Classic luminous Aero-inspired glass strip with bevel highlight.
    WindowGlass,
    /// Separated floating pill bubbles for Start/Apps and System Tray.
    Bubbles,
    /// Centered floating dock capsule with glowing running indicators.
    DockLike,
    /// Elevated Material-inspired floating surface bar.
    Matter,
    /// Super-ellipse squircle capsules and app tiles.
    Squircle,
}

impl TaskbarStylePreset {
    /// Ordered list of all taskbar style presets for UI galleries and tests.
    pub const ALL: [Self; 14] = [
        Self::InitialSetting,
        Self::TransparentClear,
        Self::TransparentAccented,
        Self::TransparentBlack,
        Self::TransparentWhite,
        Self::AcrylicClear,
        Self::AcrylicAccented,
        Self::AcrylicBlack,
        Self::AcrylicWhite,
        Self::WindowGlass,
        Self::Bubbles,
        Self::DockLike,
        Self::Matter,
        Self::Squircle,
    ];

    /// Returns `true` when this preset activates Windows 11 XAML Taskbar styling.
    #[must_use]
    pub const fn uses_deskr_surface(self) -> bool {
        !matches!(self, Self::InitialSetting)
    }

    /// Canonical `snake_case` identifier matching `assets/shell_styles/profiles.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InitialSetting => "initial_setting",
            Self::TransparentClear => "transparent_clear",
            Self::TransparentAccented => "transparent_accented",
            Self::TransparentBlack => "transparent_black",
            Self::TransparentWhite => "transparent_white",
            Self::AcrylicClear => "acrylic_clear",
            Self::AcrylicAccented => "acrylic_accented",
            Self::AcrylicBlack => "acrylic_black",
            Self::AcrylicWhite => "acrylic_white",
            Self::WindowGlass => "window_glass",
            Self::Bubbles => "bubbles",
            Self::DockLike => "dock_like",
            Self::Matter => "matter",
            Self::Squircle => "squircle",
        }
    }
}

/// Start Menu visual/layout presets (`InitialSetting` keeps native Windows Start untouched).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StartMenuStylePreset {
    /// Native Windows Start Menu (`StartMenuExperienceHost.exe`) untouched.
    #[default]
    InitialSetting,
    /// Airy frosted HostBackdrop glass Start Menu with soft rounded corners.
    Translucent,
    /// Apple-inspired Liquid Glass (`al1h3n/liquid-rust` aesthetic): optical clarity + Fresnel specular rim.
    LiquidGlass,
    /// Hides the Recommended suggestions block cleanly from native Start.
    NoRecommended,
    /// Luminous Aero blue-tinted glass surface with bright specular frame.
    DownAero,
    /// Charcoal-slate Everblush palette (`#141B1E`) with mint hairline accent.
    Everblush,
    /// Refined Fluent 2 elevation with pill search and subtle accent rim.
    Fluent2Inspired,
    /// Streamlined compact Start Menu hiding Recommended and companion toggle (`26200+`).
    MinimalCompact,
    /// Distraction-free Pinned apps & search focus (`26200+`).
    CleanPinnedFocus,
    /// Wide dual-column layout for legacy Windows 11 `22H2–24H2` (`<= 26199`).
    SideBySide,
    /// Mirrored dual-column layout (`<= 26199`).
    SideBySideReversal,
    /// Borderless split layout (`<= 26199`).
    SideBySideMinimal,
    /// Structured 3-zone menu (`<= 26199`).
    UniversityMenu,
}

impl StartMenuStylePreset {
    /// All verified Start Menu presets supported on Windows 11 Build `26200+` (`StartBlendedFlexFrame`).
    pub const BUILD_26200_PLUS: [Self; 13] = [
        Self::InitialSetting,
        Self::Translucent,
        Self::LiquidGlass,
        Self::SideBySide,
        Self::SideBySideReversal,
        Self::SideBySideMinimal,
        Self::NoRecommended,
        Self::UniversityMenu,
        Self::DownAero,
        Self::Everblush,
        Self::Fluent2Inspired,
        Self::MinimalCompact,
        Self::CleanPinnedFocus,
    ];

    /// Verified Start Menu presets supported on legacy Windows 11 Builds `22621..=26199`.
    pub const BUILD_LEGACY: [Self; 11] = [
        Self::InitialSetting,
        Self::Translucent,
        Self::LiquidGlass,
        Self::SideBySide,
        Self::SideBySideReversal,
        Self::SideBySideMinimal,
        Self::NoRecommended,
        Self::UniversityMenu,
        Self::DownAero,
        Self::Everblush,
        Self::Fluent2Inspired,
    ];

    /// Ordered list of all defined Start Menu presets.
    pub const ALL: [Self; 13] = [
        Self::InitialSetting,
        Self::Translucent,
        Self::LiquidGlass,
        Self::SideBySide,
        Self::SideBySideReversal,
        Self::SideBySideMinimal,
        Self::NoRecommended,
        Self::UniversityMenu,
        Self::DownAero,
        Self::Everblush,
        Self::Fluent2Inspired,
        Self::MinimalCompact,
        Self::CleanPinnedFocus,
    ];

    /// Returns the build-gated list of genuinely working Start Menu presets for `os_build`.
    #[must_use]
    pub const fn for_windows_build(os_build: u32) -> &'static [Self] {
        if os_build >= 26200 {
            &Self::BUILD_26200_PLUS
        } else {
            &Self::BUILD_LEGACY
        }
    }

    /// Returns `true` when this preset activates Windows 11 XAML Start Menu styling.
    #[must_use]
    pub const fn uses_deskr_launcher(self) -> bool {
        !matches!(self, Self::InitialSetting)
    }

    /// Canonical `snake_case` identifier matching `assets/shell_styles/profiles.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InitialSetting => "initial_setting",
            Self::Translucent => "translucent",
            Self::LiquidGlass => "liquid_glass",
            Self::NoRecommended => "no_recommended",
            Self::DownAero => "down_aero",
            Self::Everblush => "everblush",
            Self::Fluent2Inspired => "fluent2_inspired",
            Self::MinimalCompact => "minimal_compact",
            Self::CleanPinnedFocus => "clean_pinned_focus",
            Self::SideBySide => "side_by_side",
            Self::SideBySideReversal => "side_by_side_reversal",
            Self::SideBySideMinimal => "side_by_side_minimal",
            Self::UniversityMenu => "university_menu",
        }
    }
}

/// Non-destructive Direct2D frame styles rendered around desktop & Box icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DesktopIconStylePreset {
    /// Native frameless Windows shell icons.
    #[default]
    InitialSetting,
    /// iOS / macOS continuous super-ellipse squircle (`n ≈ 4.5`).
    AppleStyle,
    /// Samsung One UI soft rounded squircle (`n ≈ 3.2`).
    SamsungStyle,
    /// Crisp circular badge container (`n = 2.0`).
    CircularStyle,
}

impl DesktopIconStylePreset {
    /// All 4 desktop icon style presets in display order.
    pub const ALL: [Self; 4] = [
        Self::InitialSetting,
        Self::AppleStyle,
        Self::SamsungStyle,
        Self::CircularStyle,
    ];
}

/// Customizable Direct2D desktop icon frame settings (non-destructive, zero disk icon mutation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopIconStyleConfig {
    /// Selected frame contour preset.
    pub preset: DesktopIconStylePreset,
    /// Corner curvature slider percentage (`0..=100`, modulates super-ellipse exponent).
    pub corner_curvature_pct: u8,
    /// Backing plate opacity percentage (`0..=100`).
    pub backing_opacity_pct: u8,
    /// Optional custom backing plate RGB tint (`0x00RRGGBB`; `None` adapts to theme surface).
    pub backing_tint_rgb: Option<u32>,
    /// Inner shell icon scale percentage inside the frame (`50..=100`).
    pub inner_icon_scale_pct: u8,
    /// Whether to draw a crisp 1 DIP subtle rim stroke around the backing plate.
    pub subtle_border: bool,
}

impl Default for DesktopIconStyleConfig {
    fn default() -> Self {
        Self::defaults_for_preset(DesktopIconStylePreset::InitialSetting)
    }
}

impl DesktopIconStyleConfig {
    /// Returns curated visual defaults tailored to `preset`.
    #[must_use]
    pub const fn defaults_for_preset(preset: DesktopIconStylePreset) -> Self {
        match preset {
            DesktopIconStylePreset::InitialSetting => Self {
                preset,
                corner_curvature_pct: 45,
                backing_opacity_pct: 0,
                backing_tint_rgb: None,
                inner_icon_scale_pct: 100,
                subtle_border: false,
            },
            DesktopIconStylePreset::AppleStyle => Self {
                preset,
                corner_curvature_pct: 62,
                backing_opacity_pct: 82,
                backing_tint_rgb: None,
                inner_icon_scale_pct: 74,
                subtle_border: true,
            },
            DesktopIconStylePreset::SamsungStyle => Self {
                preset,
                corner_curvature_pct: 44,
                backing_opacity_pct: 84,
                backing_tint_rgb: None,
                inner_icon_scale_pct: 72,
                subtle_border: true,
            },
            DesktopIconStylePreset::CircularStyle => Self {
                preset,
                corner_curvature_pct: 0,
                backing_opacity_pct: 80,
                backing_tint_rgb: None,
                inner_icon_scale_pct: 68,
                subtle_border: true,
            },
        }
    }

    /// Computes the Lamé super-ellipse exponent `n` (`2.0` = circle, `3.2` = Samsung, `4.5` = Apple).
    #[must_use]
    pub fn superellipse_exponent(&self) -> f32 {
        let cur = f32::from(self.corner_curvature_pct.min(100)) / 100.0;
        match self.preset {
            DesktopIconStylePreset::InitialSetting => 4.0,
            DesktopIconStylePreset::CircularStyle => 2.0 + cur * 0.4,
            DesktopIconStylePreset::SamsungStyle => 2.6 + cur * 1.4,
            DesktopIconStylePreset::AppleStyle => 3.5 + cur * 2.0,
        }
    }

    /// Validates numeric ranges for all icon style fields.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.corner_curvature_pct > 100 {
            return Err(val_err(
                "desktop_icon_style.corner_curvature_pct",
                "must be 0..=100",
            ));
        }
        if self.backing_opacity_pct > 100 {
            return Err(val_err(
                "desktop_icon_style.backing_opacity_pct",
                "must be 0..=100",
            ));
        }
        if !(50..=100).contains(&self.inner_icon_scale_pct) {
            return Err(val_err(
                "desktop_icon_style.inner_icon_scale_pct",
                "must be 50..=100",
            ));
        }
        if let Some(rgb) = self.backing_tint_rgb
            && rgb > MAX_RGB_U32
        {
            return Err(val_err(
                "desktop_icon_style.backing_tint_rgb",
                "must be <= 0xFFFFFF",
            ));
        }
        Ok(())
    }
}
