//! Pure Windows OS version / build compatibility matrix and feature-gating helpers.

use serde::{Deserialize, Serialize};

/// Minimum Windows 10 build supported for full Desktop Boxes, DComp, and Direct2D (`2004 / 20H1`).
pub const MIN_WIN10_BUILD: u32 = 19041;
/// First Windows 11 release build (`21H2`).
pub const MIN_WIN11_BUILD: u32 = 22000;
/// First Windows 11 build with modern XAML Taskbar & Start Menu islands (`22H2`).
pub const MIN_WIN11_XAML_SHELL_BUILD: u32 = 22621;
/// First Windows 11 build that can carry the redesigned Start Menu via 24H2 CFR or 25H2+.
pub const MIN_WIN11_START_CFR_BUILD: u32 = 26100;
/// First Windows 11 release build defaulting to `StartBlendedFlexFrame` (`25H2`).
pub const MIN_WIN11_25H2_BUILD: u32 = 26200;

/// High-level Windows compatibility tier derived from the live OS build number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowsCompatTier {
    /// OS build could not be determined (or non-Windows host); conservatively disables shell XAML.
    Unknown,
    /// Legacy Windows build prior to Windows 10 2004 (`< 19041`).
    UnsupportedLegacy,
    /// Windows 10 (`19041..=21999`, e.g. 2004 / 20H2 / 21H2 / 22H2).
    Windows10,
    /// Windows 11 21H2 (`22000..=22620`, pre-22H2 XAML shell).
    Windows11_21H2,
    /// Windows 11 22H2 / 23H2 / 24H2 (`22621..=26199`, including 24H2 CFR updates).
    Windows11_22H2To24H2,
    /// Windows 11 25H2 / 26H2 and newer (`>= 26200`).
    Windows11_25H2Plus,
}

impl WindowsCompatTier {
    /// Human-readable label shown in Diagnostics & compatibility banners.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Windows (Unknown Build)",
            Self::UnsupportedLegacy => "Windows (Legacy Unsupported)",
            Self::Windows10 => "Windows 10",
            Self::Windows11_21H2 => "Windows 11 (21H2)",
            Self::Windows11_22H2To24H2 => "Windows 11 (22H2–24H2)",
            Self::Windows11_25H2Plus => "Windows 11 (25H2+)",
        }
    }
}

/// Authoritative per-build feature capability flags ensuring graceful degradation across OS updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsBuildCapabilities {
    /// Parsed OS build number (`0` when unknown).
    pub os_build: u32,
    /// Resolved Windows compatibility tier.
    pub tier: WindowsCompatTier,
    /// Human-readable tier label.
    pub tier_label: String,
    /// Desktop Boxes, DComp surfaces, Wallpapers, Cursors, Icon Styles, and Widgets.
    pub supports_desktop_boxes: bool,
    /// Native XAML Diagnostics Taskbar styling (`Windows 11 22H2+`).
    pub supports_xaml_taskbar: bool,
    /// Native XAML Diagnostics Start Menu styling (`Windows 11 22H2+`).
    pub supports_xaml_start_menu: bool,
    /// Windows 11 `TaskbarAl` alignment toggle (`Windows 11 21H2+`).
    pub supports_win11_taskbar_alignment: bool,
    /// Windows 11 modern top-level `IExplorerCommand` context menu (`Windows 11 21H2+`).
    pub supports_win11_modern_context_menu: bool,
    /// Start Menu folder morph animation (24H2 CFR / 25H2+ `StartBlendedFlexFrame`).
    pub supports_start_folder_morph: bool,
    /// Process EcoQoS (`ProcessPowerThrottling`) efficiency mode.
    pub supports_eco_qos: bool,
}

impl WindowsBuildCapabilities {
    /// Computes deterministic OS feature gates for a numeric Windows build (`0` = unknown).
    #[must_use]
    pub fn from_build_number(os_build: u32) -> Self {
        let tier = classify_windows_tier(os_build);
        let supports_xaml = os_build >= MIN_WIN11_XAML_SHELL_BUILD;
        let is_win11 = os_build >= MIN_WIN11_BUILD;
        Self {
            os_build,
            tier,
            tier_label: tier.label().to_owned(),
            supports_desktop_boxes: os_build == 0 || os_build >= MIN_WIN10_BUILD,
            supports_xaml_taskbar: supports_xaml,
            supports_xaml_start_menu: supports_xaml,
            supports_win11_taskbar_alignment: is_win11,
            supports_win11_modern_context_menu: is_win11,
            supports_start_folder_morph: os_build >= MIN_WIN11_START_CFR_BUILD,
            supports_eco_qos: os_build == 0 || is_win11,
        }
    }

    /// Returns a clear user-facing explanation when XAML shell styling is unsupported on this build.
    #[must_use]
    pub fn xaml_unsupported_notice(&self) -> Option<String> {
        if self.supports_xaml_taskbar && self.supports_xaml_start_menu {
            return None;
        }
        Some(format!(
            "Native XAML Taskbar & Start Menu styling requires Windows 11 22H2+ (Build {MIN_WIN11_XAML_SHELL_BUILD}+); \
             detected {} (Build {}). Desktop Boxes, Wallpapers, Cursors, Icon Styles, and Widgets work normally.",
            self.tier_label, self.os_build
        ))
    }
}

fn classify_windows_tier(os_build: u32) -> WindowsCompatTier {
    match os_build {
        0 => WindowsCompatTier::Unknown,
        1..MIN_WIN10_BUILD => WindowsCompatTier::UnsupportedLegacy,
        MIN_WIN10_BUILD..MIN_WIN11_BUILD => WindowsCompatTier::Windows10,
        MIN_WIN11_BUILD..MIN_WIN11_XAML_SHELL_BUILD => WindowsCompatTier::Windows11_21H2,
        MIN_WIN11_XAML_SHELL_BUILD..MIN_WIN11_25H2_BUILD => WindowsCompatTier::Windows11_22H2To24H2,
        _ => WindowsCompatTier::Windows11_25H2Plus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gates_features_accurately_across_windows_versions() {
        let win10 = WindowsBuildCapabilities::from_build_number(19045);
        assert_eq!(win10.tier, WindowsCompatTier::Windows10);
        assert!(win10.supports_desktop_boxes);
        assert!(!win10.supports_xaml_taskbar);
        assert!(!win10.supports_xaml_start_menu);
        assert!(!win10.supports_win11_taskbar_alignment);
        assert!(!win10.supports_win11_modern_context_menu);
        assert!(win10.xaml_unsupported_notice().is_some());

        let win11_21h2 = WindowsBuildCapabilities::from_build_number(22000);
        assert_eq!(win11_21h2.tier, WindowsCompatTier::Windows11_21H2);
        assert!(!win11_21h2.supports_xaml_taskbar);
        assert!(win11_21h2.supports_win11_taskbar_alignment);
        assert!(win11_21h2.supports_win11_modern_context_menu);

        let win11_24h2 = WindowsBuildCapabilities::from_build_number(26100);
        assert_eq!(win11_24h2.tier, WindowsCompatTier::Windows11_22H2To24H2);
        assert!(win11_24h2.supports_xaml_taskbar);
        assert!(win11_24h2.supports_xaml_start_menu);
        assert!(win11_24h2.supports_start_folder_morph);
        assert!(win11_24h2.xaml_unsupported_notice().is_none());

        let win11_26h2 = WindowsBuildCapabilities::from_build_number(26300);
        assert_eq!(win11_26h2.tier, WindowsCompatTier::Windows11_25H2Plus);
        assert!(win11_26h2.supports_xaml_taskbar);
        assert!(win11_26h2.supports_start_folder_morph);

        let unknown = WindowsBuildCapabilities::from_build_number(0);
        assert_eq!(unknown.tier, WindowsCompatTier::Unknown);
        assert!(!unknown.supports_xaml_taskbar);
    }
}
