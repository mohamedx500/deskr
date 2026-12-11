//! Human-editable `config.toml` schema, strict validation, hot-reload diffing, and fuzz entry.

use serde::{Deserialize, Serialize};

use crate::appearance::BoxAppearance;
use crate::config_reload::val_err;
use crate::cursors::CursorConfig;
use crate::error::CoreError;
use crate::snapshot::TitleVisibility;
use crate::tabs::BoxViewKind;
use crate::themes::ThemeConfig;
use crate::wallpaper::WallpaperConfig;
use crate::widgets::WidgetsConfig;

/// Current `config.toml` schema version.
pub const CONFIG_SCHEMA_VERSION: u32 = 1;
/// Hard input size cap for config parsing and fuzzing (`256 KiB`).
pub const MAX_CONFIG_BYTES: usize = 256 * 1024;
/// Minimum allowed idle persistence debounce interval in seconds (`prompt.md` §2).
pub const MIN_PERSISTENCE_DEBOUNCE_SECS: u64 = 10;

/// Theme mode preference in `[appearance]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    /// Follow OS light/dark/high-contrast setting.
    #[default]
    System,
    /// Force light theme.
    Light,
    /// Force dark theme.
    Dark,
    /// Force high-contrast accessible palette.
    HighContrast,
}

/// Logging verbosity in `[logging]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// Warning and error events only (default).
    #[default]
    Warn,
    /// Informational lifecycle events.
    Info,
    /// Detailed debug diagnostics.
    Debug,
}

/// General application preferences (`[general]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    /// Active UI locale (`"en"` or `"ar"`).
    pub locale: String,
    /// Whether per-user autostart is enabled.
    pub autostart: bool,
    /// Whether the `<= 3`-step first-run wizard has completed.
    pub first_run_completed: bool,
    /// Whether native desktop icons are hidden while boxes are active.
    pub hide_desktop_icons: bool,
    /// Optional toggle keeping unboxed desktop icons visible.
    pub unboxed_icons_stay_visible: bool,
    /// Crash count within window before Safe Mode engages.
    pub safe_mode_crash_threshold: u32,
    /// Sliding window in seconds for Safe Mode crash counting.
    pub safe_mode_window_secs: u64,
    /// Opt-in permission to check signed GitHub Releases (`false` by default; zero network when `false`).
    #[serde(default)]
    pub check_for_updates: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            locale: "en".to_owned(),
            autostart: false,
            first_run_completed: false,
            hide_desktop_icons: true,
            unboxed_icons_stay_visible: true,
            safe_mode_crash_threshold: 3,
            safe_mode_window_secs: 300,
            check_for_updates: false,
        }
    }
}

/// Visual appearance preferences (`[appearance]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    /// Theme palette mode.
    pub theme_mode: ThemeMode,
    /// Follow Windows accent color when available.
    pub use_system_accent: bool,
    /// Custom accent color (`0xRRGGBB`) used when `use_system_accent = false`.
    pub custom_accent_rgb: u32,
    /// Honor OS transparency effects toggle.
    pub respect_transparency_effects: bool,
    /// Default active box opacity (`0.05..=1.0`).
    pub default_box_opacity: f32,
    /// Default cursor-away box opacity (`0.05..=1.0`).
    pub default_away_opacity: f32,
    /// Default box title bar visibility.
    pub title_visibility: TitleVisibility,
    /// Box title font family.
    pub title_font_family: String,
    /// Box title font size in DIPs.
    pub title_font_size_dip: f32,
    /// Optional default per-box surface color (`0xRRGGBB`); `None` uses theme surface color.
    pub default_box_color_rgb: Option<u32>,
    /// Enable cached pre-blurred wallpaper frosted-glass backdrop behind translucent boxes.
    pub frosted_glass_enabled: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            use_system_accent: true,
            custom_accent_rgb: 0x0078D4,
            respect_transparency_effects: true,
            default_box_opacity: 0.82,
            default_away_opacity: 0.45,
            title_visibility: TitleVisibility::Always,
            title_font_family: "Segoe UI Variable".to_owned(),
            title_font_size_dip: 13.0,
            default_box_color_rgb: None,
            frosted_glass_enabled: true,
        }
    }
}

impl AppearanceConfig {
    /// Builds the default [`BoxAppearance`] applied when creating a new box.
    #[must_use]
    pub fn default_box_appearance(&self) -> BoxAppearance {
        BoxAppearance {
            title_visibility: self.title_visibility,
            opacity: self.default_box_opacity,
            away_opacity: self.default_away_opacity,
            color_rgb: self.default_box_color_rgb,
            title_font_family: None,
            title_font_size_dip: None,
            auto_rollup: false,
        }
    }
}

/// Snapping and default tab view preferences (`[layout]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutConfig {
    /// Snap grid step in DIPs (`4.0..=64.0`).
    pub grid_step_dip: f32,
    /// Enable grid snapping.
    pub snap_to_grid: bool,
    /// Enable monitor work-area edge snapping.
    pub snap_to_edges: bool,
    /// Enable peer box snapping.
    pub snap_to_boxes: bool,
    /// Edge/peer snap capture threshold in DIPs (`0.0..=64.0`).
    pub snap_threshold_dip: f32,
    /// Spacing gap between snapped boxes in DIPs (`0.0..=48.0`).
    pub box_gap_dip: f32,
    /// Default view kind for new tabs.
    pub default_view_kind: BoxViewKind,
    /// Default logical icon edge size (`16..=128` DIP).
    pub default_icon_size_dip: u16,
    /// Whether item names display by default.
    pub show_item_names: bool,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            grid_step_dip: 8.0,
            snap_to_grid: true,
            snap_to_edges: true,
            snap_to_boxes: true,
            snap_threshold_dip: 12.0,
            box_gap_dip: 8.0,
            default_view_kind: BoxViewKind::Grid,
            default_icon_size_dip: 48,
            show_item_names: true,
        }
    }
}

/// Box behavior and snapshot defaults (`[boxes]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoxesConfig {
    /// Toggle box visibility on empty-desktop double click.
    pub double_click_desktop_toggles: bool,
    /// Fade boxes when pointer leaves them.
    pub cursor_away_fade_enabled: bool,
    /// Delay before cursor-away fade starts in ms.
    pub cursor_away_delay_ms: u32,
    /// Target box name for newly routed desktop items when `auto_route_desktop_to_inbox` is enabled.
    pub inbox_box_name: String,
    /// Include Public Desktop items when opt-in desktop inbox routing is enabled.
    pub route_public_desktop: bool,
    /// Opt-in desktop scan into `inbox_box_name` (`false` by default: Boxes start empty).
    #[serde(default)]
    pub auto_route_desktop_to_inbox: bool,
    /// Prompt before destructive actions.
    pub confirm_destructive_actions: bool,
    /// Maximum FIFO automatic pre-destructive snapshots retained (`1..=100`).
    pub max_auto_snapshots: usize,
}

impl Default for BoxesConfig {
    fn default() -> Self {
        Self {
            double_click_desktop_toggles: true,
            cursor_away_fade_enabled: false,
            cursor_away_delay_ms: 800,
            inbox_box_name: "Inbox".to_owned(),
            route_public_desktop: false,
            auto_route_desktop_to_inbox: false,
            confirm_destructive_actions: true,
            max_auto_snapshots: 20,
        }
    }
}

/// Global and in-box keyboard shortcuts (`[hotkeys]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    /// Toggle desktop boxes visibility.
    pub toggle_boxes: String,
    /// Open `--center` Control Center.
    pub open_control_center: String,
    /// Focus in-box instant filter.
    pub quick_filter_focus: String,
    /// Quick create a new desktop box.
    #[serde(default = "default_quick_create_box")]
    pub quick_create_box: String,
}

fn default_quick_create_box() -> String {
    "Ctrl+Alt+N".to_owned()
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            toggle_boxes: "Ctrl+Alt+D".to_owned(),
            open_control_center: "Ctrl+Alt+Space".to_owned(),
            quick_filter_focus: "Ctrl+F".to_owned(),
            quick_create_box: default_quick_create_box(),
        }
    }
}

/// Resource and persistence budgets (`[performance]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceConfig {
    /// Minimum interval between idle persistence writes in seconds (`>= 10`).
    pub persistence_debounce_secs: u64,
    /// Maximum CPU icon cache byte budget (`64 KiB..=64 MiB`).
    pub icon_cache_max_bytes: usize,
    /// Maximum CPU icon cache entry count (`32..=4096`).
    pub icon_cache_max_entries: usize,
    /// Maximum resident GPU `ID2D1Bitmap1` handles (`32..=icon_cache_max_entries`).
    pub gpu_bitmap_budget: usize,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            persistence_debounce_secs: MIN_PERSISTENCE_DEBOUNCE_SECS,
            icon_cache_max_bytes: 8 * 1024 * 1024,
            icon_cache_max_entries: 512,
            gpu_bitmap_budget: 256,
        }
    }
}

/// Rotating file logging settings (`[logging]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoggingConfig {
    /// Minimum log severity.
    pub level: LogLevel,
    /// Maximum rotated log files retained (`1..=32`).
    pub max_log_files: usize,
    /// Maximum size per log file in bytes (`64 KiB..=32 MiB`).
    pub max_log_bytes: u64,
}

impl Default for LoggingConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Warn,
            max_log_files: 5,
            max_log_bytes: 2 * 1024 * 1024,
        }
    }
}

/// Root `config.toml` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Schema version (`CONFIG_SCHEMA_VERSION`).
    pub schema_version: u32,
    /// General settings.
    pub general: GeneralConfig,
    /// Appearance settings.
    pub appearance: AppearanceConfig,
    /// Layout and snapping settings.
    pub layout: LayoutConfig,
    /// Box behavior settings.
    pub boxes: BoxesConfig,
    /// Keyboard shortcuts.
    pub hotkeys: HotkeysConfig,
    /// Performance and cache budgets.
    pub performance: PerformanceConfig,
    /// Logging configuration.
    pub logging: LoggingConfig,
    /// Local wallpaper engine settings (`M2.2`).
    pub wallpaper: WallpaperConfig,
    /// Custom cursor pack, size, and opt-in overlay settings (`M2.3`).
    pub cursors: CursorConfig,
    /// Active `.deskrtheme` selection and user-mode personalization (`M2.4`).
    pub themes: ThemeConfig,
    /// Single-process widget host and 4 v1.0 core widgets (`M3`).
    pub widgets: WidgetsConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            general: GeneralConfig::default(),
            appearance: AppearanceConfig::default(),
            layout: LayoutConfig::default(),
            boxes: BoxesConfig::default(),
            hotkeys: HotkeysConfig::default(),
            performance: PerformanceConfig::default(),
            logging: LoggingConfig::default(),
            wallpaper: WallpaperConfig::default(),
            cursors: CursorConfig::default(),
            themes: ThemeConfig::default(),
            widgets: WidgetsConfig::default(),
        }
    }
}

impl Config {
    /// Parses `raw` TOML (stripping UTF-8 BOM) and enforces schema/range invariants.
    pub fn parse_and_validate(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > MAX_CONFIG_BYTES {
            return Err(val_err("config", "input exceeds 256 KiB limit"));
        }
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let parsed: Self = toml::from_str(clean)
            .map_err(|err| CoreError::Serialization(format!("invalid config.toml: {err}")))?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Serializes this configuration to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        self.validate()?;
        toml::to_string_pretty(self)
            .map_err(|err| CoreError::Serialization(format!("failed to serialize config: {err}")))
    }

    /// Validates all schema version, numeric bounds, and budget constraints.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != CONFIG_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "config",
                found: self.schema_version,
                expected: CONFIG_SCHEMA_VERSION,
            });
        }
        crate::config_reload::validate_general_and_appearance(&self.general, &self.appearance)?;
        crate::config_reload::validate_layout_and_boxes(&self.layout, &self.boxes, &self.hotkeys)?;
        crate::config_reload::validate_perf_and_logging(&self.performance, &self.logging)?;
        self.wallpaper.validate()?;
        self.cursors.validate()?;
        self.themes.validate()?;
        self.widgets.validate()
    }
}

pub use crate::config_reload::{ConfigChangeMask, ConfigHotReload, fnv1a_64, fuzz_parse_config};

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
