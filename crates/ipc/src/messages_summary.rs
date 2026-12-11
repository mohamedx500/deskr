//! Summary and projection payloads shared by IPC responses.

use deskr_core::{
    BoxId, BoxPlacement, SnapshotId, SnapshotKind, TabId, TabSort, TabSource, TitleVisibility,
    ViewMode, WallpaperMode, WidgetId,
};
use serde::{Deserialize, Serialize};

/// Role of the process connecting to `--host` over the named pipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMode {
    /// On-demand `--center` Control Center UI.
    Center,
    /// Watchdog `--guard` process.
    Guard,
    /// One-shot CLI command (`--restore-defaults`, `--shutdown`).
    Cli,
    /// Short-lived `--worker` process.
    Worker,
}

/// Summary of a desktop box returned by `ListBoxes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoxSummary {
    /// Box identifier.
    pub id: BoxId,
    /// Box title.
    pub title: String,
    /// Active tab identifier.
    pub active_tab: TabId,
    /// Number of tabs inside the box.
    pub tab_count: usize,
    /// Total item references across tabs.
    pub item_count: usize,
    /// Active placement if known.
    pub placement: Option<BoxPlacement>,
    /// Whether hover auto-rollup is enabled on this box.
    #[serde(default)]
    pub auto_rollup: bool,
    /// Title bar visibility mode.
    #[serde(default)]
    pub title_visibility: TitleVisibility,
    /// Active surface opacity (`0.05..=1.0`).
    #[serde(default = "default_box_opacity")]
    pub opacity: f32,
    /// Cursor-away opacity (`0.05..=1.0`).
    #[serde(default = "default_away_opacity")]
    pub away_opacity: f32,
    /// Optional per-box surface tint (`0xRRGGBB`).
    #[serde(default)]
    pub color_rgb: Option<u32>,
    /// Ordered tab display names for crisp overview card previews.
    #[serde(default)]
    pub tab_names: Vec<String>,
}

const fn default_box_opacity() -> f32 {
    0.82
}

const fn default_away_opacity() -> f32 {
    0.45
}

/// Detailed tab projection returned inside [`BoxDetailsInfo`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabDetailsInfo {
    /// Tab identifier.
    pub id: TabId,
    /// Tab name.
    pub name: String,
    /// Tab source specification.
    pub source: TabSource,
    /// Sort settings.
    pub sort: TabSort,
    /// View settings.
    pub view: ViewMode,
    /// Number of items in tab.
    pub item_count: usize,
}

/// Full box and tab settings returned by [`crate::IpcRequest::GetBoxDetails`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoxDetailsInfo {
    /// Box identifier.
    pub id: BoxId,
    /// Box title.
    pub title: String,
    /// Active tab identifier.
    pub active_tab: TabId,
    /// Title bar visibility mode.
    pub title_visibility: TitleVisibility,
    /// Active box opacity (`0.05..=1.0`).
    pub opacity: f32,
    /// Cursor-away opacity (`0.05..=1.0`).
    pub away_opacity: f32,
    /// Optional per-box surface color (`0xRRGGBB`).
    #[serde(default)]
    pub color_rgb: Option<u32>,
    /// Optional per-box title font family override.
    #[serde(default)]
    pub title_font_family: Option<String>,
    /// Optional per-box title font size override in DIPs (`8.0..=32.0`).
    #[serde(default)]
    pub title_font_size_dip: Option<f32>,
    /// Auto-roll up to title bar when cursor leaves, expanding smoothly on hover.
    #[serde(default)]
    pub auto_rollup: bool,
    /// Active placement.
    pub placement: Option<BoxPlacement>,
    /// Tabs owned by this box.
    pub tabs: Vec<TabDetailsInfo>,
}

/// Summary of a retained snapshot returned by `ListSnapshots`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotSummary {
    /// Snapshot identifier.
    pub id: SnapshotId,
    /// Creation time in Unix epoch seconds.
    pub created_epoch_secs: u64,
    /// Named or auto-before-destructive kind.
    pub kind: SnapshotKind,
    /// Box count captured in this snapshot.
    pub box_count: usize,
}

/// Live host status returned by `GetHostStatus`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostStatusInfo {
    /// `--host` OS process ID.
    pub host_pid: u32,
    /// Whether Safe Mode is active.
    pub safe_mode: bool,
    /// Optional human-readable Safe Mode reason.
    #[serde(default)]
    pub safe_mode_reason: Option<String>,
    /// Crash count observed in the configured Safe Mode window.
    #[serde(default)]
    pub recent_crash_count: u32,
    /// Active locale (`"en"` or `"ar"`).
    pub locale: String,
    /// Whether native desktop icons are currently hidden by `deskr`.
    pub desktop_icons_hidden: bool,
    /// Active box count.
    pub box_count: usize,
}

/// Live status of Deskr's isolated Windows 11 XAML Diagnostics styler (`deskr_xaml_styler.dll`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct XamlStylerStatusInfo {
    /// Whether `deskr_xaml_styler.dll` is attached to `explorer.exe`.
    pub attached_taskbar: bool,
    /// Whether `deskr_xaml_styler.dll` is attached to `StartMenuExperienceHost.exe`.
    pub attached_start_menu: bool,
    /// Active Taskbar preset ID (`"initial_setting"` when inactive).
    pub active_taskbar_preset: String,
    /// Active Start Menu preset ID (`"initial_setting"` when inactive).
    pub active_start_preset: String,
    /// Whether the 30-second 2-crash kill-switch (`xaml_styler_safe_disabled`) is tripped.
    pub safe_disabled: bool,
    /// Optional human-readable reason if the kill-switch tripped or DLL failed to load.
    pub disable_reason: Option<String>,
    /// Detected Windows OS build number (e.g. `26300`).
    pub os_build_number: u32,
    /// Recent non-fatal XAML selector/property warnings (gracefully skipped rules).
    pub warnings: Vec<String>,
}

/// Diagnostic snapshot returned by `GetDiagnostics`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsInfo {
    /// Product version string.
    pub version: String,
    /// Whether portable mode (`portable.flag`) is active.
    pub is_portable: bool,
    /// Resolved data root directory.
    pub data_dir: String,
    /// Resolved log directory.
    pub logs_dir: String,
    /// Last config hot-reload validation error, if any.
    pub last_config_error: Option<String>,
    /// Last embedded store error or recovery notice, if any.
    pub last_store_notice: Option<String>,
    /// Live Windows 11 XAML styler diagnostics and circuit-breaker state.
    #[serde(default)]
    pub xaml_styler: XamlStylerStatusInfo,
}

/// Live local wallpaper engine status returned by `GetWallpaperStatus`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperStatusInfo {
    /// Active configured wallpaper mode.
    pub mode: WallpaperMode,
    /// Active auto-pause reason (`None` when running or disabled).
    pub paused_reason: Option<String>,
    /// Number of discovered local slideshow image candidates.
    pub candidate_count: usize,
    /// Active `(monitor_id_or_all, image_path)` pairs applied by `deskr`.
    pub active_monitors: Vec<(String, String)>,
}

/// Live custom cursor engine status returned by `GetCursorStatus` (`M2.3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorStatusInfo {
    /// Whether custom cursors are currently active.
    pub enabled: bool,
    /// Active pack identifier.
    pub active_pack: String,
    /// Base cursor size in pixels at 96 DPI.
    pub size_px: u16,
    /// Installed cursor pack identifiers.
    pub available_packs: Vec<String>,
    /// Number of configured per-role cursor overrides.
    pub override_count: usize,
    /// Whether opt-in click ripple is enabled.
    pub click_ripple_enabled: bool,
    /// Whether opt-in cursor spotlight is enabled.
    pub spotlight_enabled: bool,
}

/// Live theme and personalization status returned by `GetThemeStatus` (`M2.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeStatusInfo {
    /// Currently active theme identifier, if any.
    pub active_theme_id: Option<String>,
    /// Whether one-click pre-theme revert is available.
    pub can_revert: bool,
    /// Available `(theme_id, display_name)` pairs.
    pub available_themes: Vec<(String, String)>,
}

/// Pomodoro control command sent over IPC (`M3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PomodoroIpcAction {
    /// Start or pause countdown.
    ToggleRun,
    /// Pause and reset to full phase duration.
    Reset,
    /// Advance immediately to next phase (`Focus <-> ShortBreak`).
    SkipPhase,
}

/// Live single-process widget host status returned by `GetWidgetStatus` (`M3`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidgetStatusInfo {
    /// Whether widget host is active (`config.widgets.enabled && !safe_mode`).
    pub enabled: bool,
    /// Count of enabled widget instances.
    pub active_count: usize,
    /// IDs of Pomodoro widgets currently ticking.
    pub running_pomodoros: Vec<WidgetId>,
    /// Ref-count of minute-boundary wall-clock subscribers.
    pub provider_minute_refs: usize,
    /// Ref-count of 1 Hz wall-clock subscribers (`show_seconds = true`).
    pub provider_second_refs: usize,
}
