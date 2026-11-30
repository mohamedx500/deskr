//! Interactive action variants dispatched by `--center` Control Center UI controls.

use std::path::PathBuf;

use deskr_core::{
    BoxId, ClockSkin, SnapshotId, TabId, TaskbarAlignment, ThemeMode, WallpaperMode,
    WallpaperPosition, WidgetId, WidgetKind,
};
use deskr_ipc::PomodoroIpcAction;

use crate::state::CenterNavTab;

/// Interactive action triggered by clicking or activating a Control Center element.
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
    /// Toggle opt-in permission for signed GitHub release checks (`false` by default).
    ToggleCheckUpdatesOptIn,
    /// Explicitly run a signed GitHub release check (only connects when opt-in is enabled).
    CheckForUpdates,
    /// Clear Safe Mode on `--host`.
    ClearSafeMode,
    /// Restore journaled Windows defaults.
    RestoreDefaults,
    /// Copy PII-scrubbed diagnostic report to clipboard.
    CopyDiagnostics,
    /// Preview a local or curated wallpaper before applying.
    PreviewWallpaper(String),
    /// Apply the currently previewed wallpaper as static background.
    ApplyPreviewedWallpaper,
    /// Apply the currently previewed wallpaper and its matched night pair in Day/Night mode.
    ApplyPreviewedDayNight,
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
    /// Preview a cursor theme in the multi-role stage before applying.
    PreviewCursorPack(String),
    /// Apply the currently previewed cursor theme (`M2.3`).
    ApplyPreviewedCursorPack,
    /// Directly select and apply cursor pack identifier (`M2.3`).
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
    /// Preview a theme in the desktop composition stage before applying.
    PreviewTheme(String),
    /// Apply the currently previewed theme.
    ApplyPreviewedTheme,
    /// Directly apply theme `theme_id` (`M2.4`).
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
    /// Focus the instant Settings Search bar (`M3`).
    FocusSearch,
    /// Clear the instant Settings Search query (`M3`).
    ClearSearch,
    /// Preview a core widget kind in the catalog before adding.
    PreviewWidgetKind(WidgetKind),
    /// Toggle master desktop widget host (`M3`).
    ToggleWidgetsEnabled,
    /// Seed all 4 core widgets (`Clock`, `DateCalendar`, `Notes`, `Pomodoro`).
    SeedDefaultWidgets,
    /// Add one of the 4 core widgets.
    AddWidget(WidgetKind),
    /// Select active widget in the `Widgets` tab.
    SelectWidget(WidgetId),
    /// Remove a widget instance.
    RemoveWidget(WidgetId),
    /// Toggle pin/unpin on a widget instance.
    ToggleWidgetPinned(WidgetId),
    /// Cycle widget backdrop opacity.
    CycleWidgetOpacity(WidgetId),
    /// Set Clock widget skin (`Digital`, `AnalogMinimal`, `AnalogClassic`).
    SetClockSkin(WidgetId, ClockSkin),
    /// Toggle 24-hour clock format.
    ToggleClock24h(WidgetId),
    /// Toggle Clock seconds hand/digits.
    ToggleClockSeconds(WidgetId),
    /// Toggle Eastern Arabic-Indic digits on Clock.
    ToggleClockArabicDigits(WidgetId),
    /// Open native `.ics` picker to import calendar agenda events.
    ImportWidgetIcs(WidgetId),
    /// Cycle Notes widget preset text.
    CycleWidgetNotePreset(WidgetId),
    /// Clear Notes widget body.
    ClearWidgetNote(WidgetId),
    /// Control Pomodoro widget (`ToggleRun`, `Reset`, `SkipPhase`).
    PomodoroControl(WidgetId, PomodoroIpcAction),
    /// Toggle Pomodoro preset between `25/5` and `50/10` minutes.
    CyclePomodoroDuration(WidgetId),
}
