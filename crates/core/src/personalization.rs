//! User-mode taskbar and desktop-icon personalization configuration & snapshots (`M2.4`).

use serde::{Deserialize, Serialize};

use crate::config_reload::val_err;
use crate::error::CoreError;

/// Documented user-mode Windows 11 taskbar alignment (`HKCU\...\Explorer\Advanced\TaskbarAl`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarAlignment {
    /// Left-aligned taskbar (`TaskbarAl = 0`).
    Left,
    /// Center-aligned taskbar (`TaskbarAl = 1`).
    #[default]
    Center,
}

/// Optional user-mode Windows taskbar and desktop-icon personalization (`prompt.md` §5.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct PersonalizationConfig {
    /// Whether `deskr` actively manages user-mode taskbar/desktop personalization.
    pub enabled: bool,
    /// Optional Windows 11 taskbar alignment (`TaskbarAl`).
    pub taskbar_alignment: Option<TaskbarAlignment>,
    /// Optional taskbar auto-hide state (`SHAppBarMessage(ABM_SETSTATE)`).
    pub taskbar_auto_hide: Option<bool>,
    /// Optional OS shell transparency toggle (`Personalize\EnableTransparency`).
    pub taskbar_transparency: Option<bool>,
    /// Optional desktop icon logical pixel size (`32`, `48`, or `96`).
    pub desktop_icon_size_px: Option<u16>,
    /// Optional desktop icon grid spacing in pixels (`48..=150`, stored as negative twips in `WindowMetrics`).
    pub desktop_icon_spacing_px: Option<i16>,
}

impl PersonalizationConfig {
    /// Validates optional icon size (`16..=128`) and spacing (`48..=150`) bounds.
    pub fn validate(&self) -> Result<(), CoreError> {
        if let Some(sz) = self.desktop_icon_size_px
            && !(16..=128).contains(&sz)
        {
            return Err(val_err(
                "themes.personalization.desktop_icon_size_px",
                "must be within 16..=128",
            ));
        }
        if let Some(sp) = self.desktop_icon_spacing_px
            && !(48..=150).contains(&sp)
        {
            return Err(val_err(
                "themes.personalization.desktop_icon_spacing_px",
                "must be within 48..=150",
            ));
        }
        Ok(())
    }
}

/// Captured pre-modification user-mode taskbar & desktop icon state for restoration (`M2.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PersonalizationSnapshot {
    /// Original `Explorer\Advanced\TaskbarAl` DWORD (`None` if absent).
    pub original_taskbar_al: Option<u32>,
    /// Original `ABM_GETSTATE` auto-hide flag (`None` if unmodified).
    pub original_auto_hide: Option<bool>,
    /// Original `Personalize\EnableTransparency` DWORD (`None` if absent).
    pub original_transparency: Option<u32>,
    /// Original `Desktop\IconSize` DWORD (`None` if absent).
    pub original_icon_size: Option<u32>,
    /// Original `WindowMetrics\IconSpacing` REG_SZ (`None` if absent).
    #[serde(default)]
    pub original_icon_spacing: Option<String>,
    /// Original `WindowMetrics\IconVerticalSpacing` REG_SZ (`None` if absent).
    #[serde(default)]
    pub original_icon_v_spacing: Option<String>,
    /// Whether per-field dirty tracking flags below are authoritative.
    #[serde(default)]
    pub modified_fields_tracked: bool,
    /// True only if `deskr` modified `TaskbarAl`.
    #[serde(default)]
    pub modified_taskbar_al: bool,
    /// True only if `deskr` modified taskbar auto-hide (`ABM_SETSTATE`).
    #[serde(default)]
    pub modified_auto_hide: bool,
    /// True only if `deskr` modified `EnableTransparency`.
    #[serde(default)]
    pub modified_transparency: bool,
    /// True only if `deskr` modified `Desktop\IconSize`.
    #[serde(default)]
    pub modified_icon_size: bool,
    /// True only if `deskr` modified `WindowMetrics\IconSpacing`/`IconVerticalSpacing`.
    #[serde(default)]
    pub modified_icon_spacing: bool,
    /// Whether `deskr` actively mutated user-mode personalization during this session.
    pub modified_by_deskr: bool,
}
