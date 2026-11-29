//! State model and `--host` IPC synchronization for `--center`.

use std::path::PathBuf;

use deskr_core::{
    BoxId, Config, CursorRole, SnapshotId, TabId, TaskbarAlignment, ThemeMode, WallpaperMode,
    WallpaperPosition,
};
use deskr_features::i18n::LocaleCatalog;
use deskr_ipc::{
    BoxDetailsInfo, BoxSummary, CursorStatusInfo, DiagnosticsInfo, HostStatusInfo, IpcRequest,
    IpcResponse, SnapshotSummary, ThemeStatusInfo, WallpaperStatusInfo,
};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::{LayoutDirection, OsVisualSnapshot};

use crate::CenterError;
use crate::bridge::CenterPlatformBridge;

/// Left-rail navigation tabs active in Control Center (`Boxes`, `Wallpapers`, `Settings`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CenterNavTab {
    /// Desktop box, tab, view, sort, and snapshot controls.
    #[default]
    Boxes,
    /// Local `IDesktopWallpaper` modes, fit, schedules, and auto-pause controls (`M2.2`).
    Wallpapers,
    /// `.deskrtheme` bundles, one-click apply/revert, and user-mode personalization (`M2.4`).
    Themes,
    /// Custom cursor packs, DPI size scaling, live preview, overlays, and default restore (`M2.3`).
    Cursors,
    /// Language, theme, autostart, desktop icons, hotkeys, and diagnostics.
    Settings,
}

/// Interactive `<= 3`-step First-Run Wizard state (`!config.general.first_run_completed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WizardState {
    /// Active wizard step (`1..=3`).
    pub step: u8,
    /// `true` = Media + Inbox rule boxes; `false` = single empty box.
    pub auto_organize: bool,
    /// Selected theme mode.
    pub theme_mode: ThemeMode,
    /// Selected locale (`"en"` or `"ar"`).
    pub locale: String,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            step: 1,
            auto_organize: true,
            theme_mode: ThemeMode::System,
            locale: "en".to_owned(),
        }
    }
}

/// Interactive action triggered by clicking a Control Center element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CenterAction {
    /// Switch left-rail tab.
    SelectNav(CenterNavTab),
    /// Wizard Step 1 preset choice.
    WizardSelectPreset(bool),
    /// Wizard Step 2 locale choice.
    WizardSelectLocale(String),
    /// Wizard Step 2 theme choice.
    WizardSelectTheme(ThemeMode),
    /// Go back one wizard step.
    WizardBack,
    /// Advance one wizard step.
    WizardNext,
    /// Finish wizard and apply preset on `--host`.
    WizardFinish,
    /// Select a box in the Boxes view.
    SelectBox(BoxId),
    /// Create a new empty box.
    CreateBox,
    /// Toggle frozen state on selected box.
    ToggleBoxFrozen,
    /// Cycle title bar visibility on selected box.
    CycleTitleVisibility,
    /// Cycle active opacity on selected box.
    CycleBoxOpacity,
    /// Cycle cursor-away opacity on selected box.
    CycleAwayOpacity,
    /// Set optional per-box surface color (`None` resets to theme default).
    SetBoxColor(Option<u32>),
    /// Cycle per-box title font family override.
    CycleTitleFontFamily,
    /// Step per-box title font size override (`-2` or `+2` DIPs).
    StepTitleFontSize(i8),
    /// Toggle frosted glass backdrop globally.
    ToggleFrostedGlass,
    /// Switch active tab on selected box.
    SelectTab(TabId),
    /// Add a new manual tab to selected box.
    AddTab,
    /// Remove the currently active tab from selected box.
    RemoveTab,
    /// Cycle sort mode on active tab.
    CycleSortMode,
    /// Cycle view kind/icon size on active tab.
    CycleViewMode,
    /// Create a named snapshot.
    CreateSnapshot,
    /// Restore snapshot `SnapshotId`.
    RestoreSnapshot(SnapshotId),
    /// Switch active language (`"en"` / `"ar"`).
    SetLocale(String),
    /// Switch theme mode.
    SetThemeMode(ThemeMode),
    /// Toggle per-user autostart.
    ToggleAutostart,
    /// Toggle hiding native desktop icons.
    ToggleHideIcons,
    /// Toggle keeping unboxed icons visible.
    ToggleUnboxedIcons,
    /// Toggle cursor-away box fade.
    ToggleCursorFade,
    /// Toggle empty-desktop double-click show/hide.
    ToggleDoubleClick,
    /// Clear Safe Mode on `--host`.
    ClearSafeMode,
    /// Restore journaled Windows defaults.
    RestoreDefaults,
    /// Copy PII-scrubbed diagnostic report to clipboard.
    CopyDiagnostics,
    /// Switch local wallpaper mode (`Disabled`, `StaticPerMonitor`, `Slideshow`, `DayNight`).
    SetWallpaperMode(WallpaperMode),
    /// Switch OS wallpaper fit mode (`Fill`, `Fit`, `Stretch`, `Tile`, `Center`, `Span`).
    SetWallpaperFit(WallpaperPosition),
    /// Cycle slideshow schedule (`IntervalSecs`, `TimeOfDayHours`, `OnLogin`).
    CycleWallpaperSchedule,
    /// Toggle slideshow shuffle order.
    ToggleWallpaperShuffle,
    /// Manually advance to the next local slideshow image.
    NextWallpaperSlide,
    /// Import the user's Pictures folder into local slideshow sources.
    ImportPicturesFolder,
    /// Open native file picker to import local wallpaper images (`M2.2`).
    PickWallpaperPaths,
    /// Import dropped wallpaper image files/folders (`WM_DROPFILES`, `M2.2`).
    DropWallpaperFiles(Vec<PathBuf>),
    /// Toggle auto-pause on fullscreen apps and games.
    TogglePauseFullscreen,
    /// Toggle auto-pause when desktop is covered.
    TogglePauseCovered,
    /// Toggle auto-pause on Battery Saver.
    TogglePauseBattery,
    /// Toggle auto-pause when screen is off or session is locked.
    TogglePauseLocked,
    /// Toggle auto-pause in Remote Desktop sessions.
    TogglePauseRemote,
    /// Toggle auto-pause on user inactivity.
    TogglePauseIdle,
    /// Toggle custom cursors on or off (`M2.3`).
    ToggleCursorsEnabled,
    /// Select active cursor pack identifier (`M2.3`).
    SelectCursorPack(String),
    /// Set cursor base size in pixels (`32`, `48`, `64`, `96`).
    SetCursorSize(u16),
    /// Toggle opt-in click ripple overlay.
    ToggleCursorRipple,
    /// Toggle opt-in cursor spotlight halo.
    ToggleCursorSpotlight,
    /// Open native folder picker to import a custom cursor pack (`M2.3`).
    ImportCursorPack,
    /// Export active cursor pack to disk.
    ExportCursorPack,
    /// Cycle selected cursor role for per-role override (`M2.3`).
    CycleCursorRole,
    /// Pick a `.cur`/`.ani`/`.svg` override file for `selected_cursor_role` (`M2.3`).
    PickCursorRoleOverride,
    /// Clear override on `selected_cursor_role` (`M2.3`).
    ClearCursorRoleOverride,
    /// Restore Windows default cursors immediately.
    RestoreDefaultCursors,
    /// One-click apply theme `theme_id` (`M2.4`).
    ApplyTheme(String),
    /// One-click revert last applied theme (`M2.4`).
    RevertTheme,
    /// Open native file picker to import a `.deskrtheme` bundle (`M2.4`).
    ImportThemeBundle,
    /// Export active setup as `.deskrtheme` bundle (`M2.4`).
    ExportThemeBundle,
    /// Toggle user-mode taskbar & desktop icon personalization (`M2.4`).
    TogglePersonalizationEnabled,
    /// Set Windows 11 taskbar alignment (`Left` / `Center`).
    SetTaskbarAlignment(TaskbarAlignment),
    /// Toggle taskbar auto-hide (`ABM_SETSTATE`).
    ToggleTaskbarAutoHide,
    /// Toggle shell transparency (`EnableTransparency`).
    ToggleTaskbarTransparency,
    /// Cycle desktop icon logical pixel size (`32`, `48`, `96`).
    CycleDesktopIconSize,
    /// Cycle desktop icon grid spacing (`None`, `75`, `96`, `120` px).
    CycleDesktopIconSpacing,
}

/// Complete Control Center UI state projected from `--host` over IPC.
#[derive(Debug, Clone)]
pub struct CenterState {
    /// Active host status.
    pub status: Option<HostStatusInfo>,
    /// Active configuration.
    pub config: Config,
    /// All desktop boxes.
    pub boxes: Vec<BoxSummary>,
    /// Selected box details.
    pub selected_box: Option<BoxDetailsInfo>,
    /// Retained snapshots.
    pub snapshots: Vec<SnapshotSummary>,
    /// Host diagnostic metadata.
    pub diagnostics: Option<DiagnosticsInfo>,
    /// Live local wallpaper engine status (`M2.2`).
    pub wallpaper_status: Option<WallpaperStatusInfo>,
    /// Live custom cursor engine status (`M2.3`).
    pub cursor_status: Option<CursorStatusInfo>,
    /// Live theme and personalization status (`M2.4`).
    pub theme_status: Option<ThemeStatusInfo>,
    /// Current left-rail section.
    pub nav: CenterNavTab,
    /// First-run wizard state.
    pub wizard: WizardState,
    /// Vertical scroll offset in DIPs.
    pub scroll_y: f32,
    /// Optional status feedback banner text.
    pub status_banner: Option<String>,
    /// Current OS visual preferences.
    pub os_prefs: OsVisualPreferences,
    /// OS build string (`Segoe UI Variable` vs `Segoe UI`).
    pub os_build: String,
    /// Index of currently hovered interactive control.
    pub hovered_idx: Option<usize>,
    /// Currently selected cursor role for per-role override controls (`M2.3`).
    pub selected_cursor_role: CursorRole,
}

impl CenterState {
    /// Creates initial state seeded with `os_prefs` and `os_build`.
    #[must_use]
    pub fn new(os_prefs: OsVisualPreferences, os_build: String) -> Self {
        Self {
            status: None,
            config: Config::default(),
            boxes: Vec::new(),
            selected_box: None,
            snapshots: Vec::new(),
            diagnostics: None,
            wallpaper_status: None,
            cursor_status: None,
            theme_status: None,
            nav: CenterNavTab::Boxes,
            wizard: WizardState::default(),
            scroll_y: 0.0,
            status_banner: None,
            os_prefs,
            os_build,
            hovered_idx: None,
            selected_cursor_role: CursorRole::Arrow,
        }
    }

    /// Returns the effective locale tag (wizard preview overrides config while onboarding).
    #[must_use]
    pub fn effective_locale(&self) -> &str {
        if !self.config.general.first_run_completed {
            &self.wizard.locale
        } else {
            &self.config.general.locale
        }
    }

    /// Loads localized string catalog for the effective locale.
    #[must_use]
    pub fn catalog(&self) -> LocaleCatalog {
        LocaleCatalog::for_locale(self.effective_locale())
    }

    /// Returns active [`LayoutDirection`] (`Rtl` for Arabic, `Ltr` otherwise).
    #[must_use]
    pub fn direction(&self) -> LayoutDirection {
        self.catalog().direction()
    }

    /// Converts OS preferences to `ui-kit` visual snapshot.
    #[must_use]
    pub fn visual_snapshot(&self) -> OsVisualSnapshot {
        OsVisualSnapshot {
            high_contrast: self.os_prefs.high_contrast,
            dark_mode: self.os_prefs.dark_mode,
            transparency_enabled: self.os_prefs.transparency_enabled,
            accent_rgb: self.os_prefs.accent_rgb,
            hc_bg_rgb: self.os_prefs.hc_bg_rgb,
            hc_text_rgb: self.os_prefs.hc_text_rgb,
            hc_highlight_rgb: self.os_prefs.hc_highlight_rgb,
            text_scale_factor: self.os_prefs.text_scale_factor,
        }
    }

    /// Fetches status, config, boxes, selected box details, and snapshots from `--host`.
    pub fn refresh_from_host(
        &mut self,
        bridge: &mut dyn CenterPlatformBridge,
    ) -> Result<(), CenterError> {
        self.os_prefs = bridge.read_visual_prefs();
        if let Ok(IpcResponse::HostStatus(st)) = bridge.send_ipc(IpcRequest::GetHostStatus) {
            self.status = Some(st);
        }
        if let Ok(IpcResponse::Config(cfg)) = bridge.send_ipc(IpcRequest::GetConfig) {
            self.wizard.locale = cfg.general.locale.clone();
            self.wizard.theme_mode = cfg.appearance.theme_mode;
            self.config = *cfg;
        }
        if let Ok(IpcResponse::Boxes(boxes)) = bridge.send_ipc(IpcRequest::ListBoxes) {
            self.boxes = boxes;
        }
        let target_id = self
            .selected_box
            .as_ref()
            .map(|b| b.id)
            .filter(|id| self.boxes.iter().any(|b| b.id == *id))
            .or_else(|| self.boxes.first().map(|b| b.id));
        self.selected_box =
            target_id.and_then(|id| match bridge.send_ipc(IpcRequest::GetBoxDetails(id)) {
                Ok(IpcResponse::BoxDetails(d)) => Some(d),
                _ => None,
            });
        if let Ok(IpcResponse::Snapshots(snaps)) = bridge.send_ipc(IpcRequest::ListSnapshots) {
            self.snapshots = snaps;
        }
        if let Ok(IpcResponse::Diagnostics(diag)) = bridge.send_ipc(IpcRequest::GetDiagnostics) {
            self.diagnostics = Some(diag);
        }
        if let Ok(IpcResponse::WallpaperStatus(ws)) =
            bridge.send_ipc(IpcRequest::GetWallpaperStatus)
        {
            self.wallpaper_status = Some(ws);
        }
        if let Ok(IpcResponse::CursorStatus(cs)) = bridge.send_ipc(IpcRequest::GetCursorStatus) {
            self.cursor_status = Some(cs);
        }
        if let Ok(IpcResponse::ThemeStatus(ts)) = bridge.send_ipc(IpcRequest::GetThemeStatus) {
            self.theme_status = Some(ts);
        }
        Ok(())
    }
}
