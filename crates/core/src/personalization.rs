//! User-mode Windows theme, taskbar, Start Menu, and desktop-icon personalization (`M2.4` / Phase 3).

use serde::{Deserialize, Serialize};

use crate::appearance::MAX_RGB_U32;
use crate::config::ThemeMode;
use crate::config_reload::val_err;
use crate::error::CoreError;
pub use crate::personalization_presets::{
    DesktopIconStyleConfig, DesktopIconStylePreset, StartMenuStylePreset, TaskbarStylePreset,
};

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

const fn default_taskbar_opacity_pct() -> u8 {
    82
}

const fn default_start_menu_opacity_pct() -> u8 {
    82
}

const fn default_start_menu_folder_morph() -> bool {
    true
}

fn default_start_menu_hotkey() -> String {
    "Ctrl+Alt+Space".to_owned()
}

/// Optional user-mode Windows personalization suite (OS theme/accent, Taskbar, Start Menu, Desktop Icons).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonalizationConfig {
    /// Whether `deskr` actively manages user-mode Windows personalization.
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
    /// Optional Windows Light/Dark System & App theme override (`AppsUseLightTheme`/`SystemUsesLightTheme`).
    pub os_theme_mode: Option<ThemeMode>,
    /// Optional Windows DWM & Explorer Accent color (`0x00RRGGBB`).
    pub os_accent_rgb: Option<u32>,
    /// When `true`, extracts perceptual OKLab accent & light/dark tone automatically from active wallpaper.
    pub auto_match_wallpaper_accent: bool,
    /// Active Taskbar Styler preset (`InitialSetting` keeps native Explorer untouched).
    pub taskbar_style: TaskbarStylePreset,
    /// When `true`, never hides native `Shell_TrayWnd` (applies only `TaskbarAl`, `AutoHide`, transparency).
    pub taskbar_native_explorer_only: bool,
    /// Custom opacity percentage (`0..=100`) for Deskr's Taskbar surface.
    #[serde(default = "default_taskbar_opacity_pct")]
    pub taskbar_opacity_pct: u8,
    /// Optional custom tint RGB (`0x00RRGGBB`) for Deskr's Taskbar surface.
    pub taskbar_tint_rgb: Option<u32>,
    /// Active Start Menu Styler preset (`InitialSetting` keeps native Windows Start untouched).
    pub start_menu_style: StartMenuStylePreset,
    /// Custom opacity percentage (`0..=100`) for Start Menu surfaces (`AcrylicBorder`, folder cards).
    #[serde(default = "default_start_menu_opacity_pct")]
    pub start_menu_opacity_pct: u8,
    /// Optional custom tint RGB (`0x00RRGGBB`) for Start Menu surfaces.
    #[serde(default)]
    pub start_menu_tint_rgb: Option<u32>,
    /// Enables smooth GPU-composited spring morph animations when opening/closing Start folders.
    #[serde(default = "default_start_menu_folder_morph")]
    pub start_menu_folder_morph: bool,
    /// Global `RegisterHotKey` chord to toggle Deskr's Start Launcher (zero `WH_KEYBOARD_LL` hook).
    #[serde(default = "default_start_menu_hotkey")]
    pub start_menu_hotkey: String,
    /// Non-destructive Direct2D icon frame style applied to desktop & Box icons.
    pub desktop_icon_style: DesktopIconStyleConfig,
    /// Persistent safety circuit breaker tripped if Explorer or Start restarts twice within 30s.
    #[serde(default)]
    pub xaml_styler_safe_disabled: bool,
    /// Optional human-readable reason recorded when `xaml_styler_safe_disabled` tripped.
    #[serde(default)]
    pub xaml_styler_disable_reason: Option<String>,
}

impl Default for PersonalizationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            taskbar_alignment: None,
            taskbar_auto_hide: None,
            taskbar_transparency: None,
            desktop_icon_size_px: None,
            desktop_icon_spacing_px: None,
            os_theme_mode: None,
            os_accent_rgb: None,
            auto_match_wallpaper_accent: false,
            taskbar_style: TaskbarStylePreset::InitialSetting,
            taskbar_native_explorer_only: false,
            taskbar_opacity_pct: default_taskbar_opacity_pct(),
            taskbar_tint_rgb: None,
            start_menu_style: StartMenuStylePreset::InitialSetting,
            start_menu_opacity_pct: default_start_menu_opacity_pct(),
            start_menu_tint_rgb: None,
            start_menu_folder_morph: default_start_menu_folder_morph(),
            start_menu_hotkey: default_start_menu_hotkey(),
            desktop_icon_style: DesktopIconStyleConfig::default(),
            xaml_styler_safe_disabled: false,
            xaml_styler_disable_reason: None,
        }
    }
}

impl PersonalizationConfig {
    /// Returns `true` when real Windows 11 XAML Taskbar styling should be active.
    #[must_use]
    pub const fn wants_deskr_taskbar_surface(&self) -> bool {
        self.enabled
            && !self.xaml_styler_safe_disabled
            && self.taskbar_style.uses_deskr_surface()
            && !self.taskbar_native_explorer_only
    }

    /// Returns `true` when real Windows 11 XAML Start Menu styling should be active.
    #[must_use]
    pub const fn wants_deskr_start_menu(&self) -> bool {
        self.enabled
            && !self.xaml_styler_safe_disabled
            && self.start_menu_style.uses_deskr_launcher()
    }

    /// Validates bounds for all personalization fields.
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
        if self.taskbar_opacity_pct > 100 {
            return Err(val_err(
                "themes.personalization.taskbar_opacity_pct",
                "must be within 0..=100",
            ));
        }
        if self.start_menu_opacity_pct > 100 {
            return Err(val_err(
                "themes.personalization.start_menu_opacity_pct",
                "must be within 0..=100",
            ));
        }
        if let Some(rgb) = self.os_accent_rgb
            && rgb > MAX_RGB_U32
        {
            return Err(val_err(
                "themes.personalization.os_accent_rgb",
                "must be <= 0xFFFFFF",
            ));
        }
        if let Some(rgb) = self.taskbar_tint_rgb
            && rgb > MAX_RGB_U32
        {
            return Err(val_err(
                "themes.personalization.taskbar_tint_rgb",
                "must be <= 0xFFFFFF",
            ));
        }
        if let Some(rgb) = self.start_menu_tint_rgb
            && rgb > MAX_RGB_U32
        {
            return Err(val_err(
                "themes.personalization.start_menu_tint_rgb",
                "must be <= 0xFFFFFF",
            ));
        }
        self.desktop_icon_style.validate()
    }
}

/// Captured pre-modification OS personalization state for 100% reversible restoration & `--guard` replay.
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
    /// Original `Personalize\AppsUseLightTheme` DWORD (`None` if absent).
    #[serde(default)]
    pub original_apps_light_theme: Option<u32>,
    /// Original `Personalize\SystemUsesLightTheme` DWORD (`None` if absent).
    #[serde(default)]
    pub original_system_light_theme: Option<u32>,
    /// Original `Personalize\ColorPrevalence` DWORD (`None` if absent).
    #[serde(default)]
    pub original_color_prevalence: Option<u32>,
    /// Original `DWM\AccentColor` DWORD (`None` if absent).
    #[serde(default)]
    pub original_dwm_accent_color: Option<u32>,
    /// Original `DWM\ColorizationColor` DWORD (`None` if absent).
    #[serde(default)]
    pub original_dwm_colorization_color: Option<u32>,
    /// Original `DWM\ColorPrevalence` DWORD (`None` if absent).
    #[serde(default)]
    pub original_dwm_color_prevalence: Option<u32>,
    /// Original 32-byte `Explorer\Accent\AccentPalette` REG_BINARY (`None` if absent).
    #[serde(default)]
    pub original_accent_palette: Option<Vec<u8>>,
    /// Original `Explorer\Accent\StartColorMenu` DWORD (`None` if absent).
    #[serde(default)]
    pub original_start_color_menu: Option<u32>,
    /// Original `Explorer\Accent\AccentColorMenu` DWORD (`None` if absent).
    #[serde(default)]
    pub original_accent_color_menu: Option<u32>,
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
    /// True only if `deskr` modified `AppsUseLightTheme` / `SystemUsesLightTheme`.
    #[serde(default)]
    pub modified_os_theme: bool,
    /// True only if `deskr` modified Windows DWM / Explorer Accent colors or palette.
    #[serde(default)]
    pub modified_os_accent: bool,
    /// True when `deskr` hid native `Shell_TrayWnd`/`Shell_SecondaryTrayWnd` for a custom Taskbar preset.
    #[serde(default)]
    pub modified_taskbar_hidden: bool,
    /// Whether `deskr` actively mutated user-mode personalization during this session.
    pub modified_by_deskr: bool,
}
