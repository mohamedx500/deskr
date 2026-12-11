//! Phase 1 IPC message payloads, summaries, and handshake contracts.

use deskr_core::{
    BoxId, BoxPlacement, CatalogDownloadProgress, CleanupScope, Config, SnapshotId, TabId, TabSort,
    TabSource, ThemeMode, TitleVisibility, ViewMode, WidgetId, WidgetKind,
};
use serde::{Deserialize, Serialize};

pub use crate::messages_summary::{
    BoxDetailsInfo, BoxSummary, ClientMode, DiagnosticsInfo, HostStatusInfo, SnapshotSummary,
    TabDetailsInfo, WallpaperStatusInfo,
};

/// Structured IPC error classification returned inside [`IpcResponse::Error`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpcErrorCode {
    /// Unsupported protocol version during `Hello`.
    VersionMismatch,
    /// Target entity was not found.
    NotFound,
    /// Target box is frozen.
    BoxFrozen,
    /// Request validation failed.
    Validation,
    /// Internal host or persistence error.
    Internal,
}

/// Top-level IPC payload wrapper inside [`crate::IpcEnvelope`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IpcPayload {
    /// Request sent from client to `--host`.
    Request(IpcRequest),
    /// Response sent from `--host` to client.
    Response(IpcResponse),
    /// Unsolicited event broadcast by `--host`.
    Event(IpcEvent),
}

/// Phase 1 IPC requests sent to `--host`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IpcRequest {
    /// Mandatory version negotiation handshake.
    Hello {
        /// Preferred client protocol version.
        client_version: u32,
        /// Minimum protocol version accepted by the client.
        min_supported_version: u32,
        /// Connecting client role.
        client_mode: ClientMode,
        /// Connecting client OS PID.
        pid: u32,
    },
    /// Health probe.
    Ping,
    /// Query host runtime status.
    GetHostStatus,
    /// Query diagnostic paths and recent errors.
    GetDiagnostics,
    /// Assemble a PII-scrubbed diagnostic report suitable for clipboard copy.
    GetDiagnosticReport,
    /// Clear Safe Mode flag after user acknowledgement.
    ClearSafeMode,
    /// List current boxes and placements.
    ListBoxes,
    /// Create a new desktop box.
    CreateBox {
        /// Initial box title.
        title: String,
        /// Initial placement.
        placement: BoxPlacement,
    },
    /// Update an existing box placement.
    UpdateBoxLayout {
        /// Target box identifier.
        box_id: BoxId,
        /// New placement.
        placement: BoxPlacement,
    },
    /// Delete a box (recording an automatic pre-destructive snapshot).
    DeleteBox {
        /// Target box identifier.
        box_id: BoxId,
    },
    /// Clean up missing items in the requested scope.
    CleanupMissingItems {
        /// Cleanup scope.
        scope: CleanupScope,
    },
    /// Create a named workspace snapshot.
    CreateSnapshot {
        /// Snapshot label.
        name: String,
    },
    /// List all retained snapshots.
    ListSnapshots,
    /// Restore a previously captured snapshot.
    RestoreSnapshot {
        /// Snapshot identifier.
        snapshot_id: SnapshotId,
    },
    /// Trigger immediate `config.toml` / `motion.toml` reload.
    ReloadConfig,
    /// Toggle native desktop icon visibility.
    SetDesktopIconsVisible {
        /// `true` to show native desktop icons, `false` to hide.
        visible: bool,
    },
    /// Toggle per-user autostart registration.
    SetAutostart {
        /// Whether autostart should be enabled.
        enabled: bool,
    },
    /// Immediately restore journaled Windows defaults.
    RestoreDefaults,
    /// Read active `config.toml` snapshot from `--host`.
    GetConfig,
    /// Validate, apply, and persist an updated `Config` on `--host`.
    UpdateConfig(Box<Config>),
    /// Query full box and tab details for `--center`.
    GetBoxDetails(BoxId),
    /// Update box title, freeze, title visibility, opacity, color, and title font settings.
    UpdateBoxSettings {
        /// Target box identifier.
        box_id: BoxId,
        /// Updated title.
        title: String,
        /// Freeze position/size.
        frozen: bool,
        /// Title bar visibility.
        title_visibility: TitleVisibility,
        /// Active opacity (`0.05..=1.0`).
        opacity: f32,
        /// Cursor-away opacity (`0.05..=1.0`).
        away_opacity: f32,
        /// Optional per-box surface color (`0xRRGGBB`).
        #[serde(default)] color_rgb: Option<u32>,
        /// Optional per-box title font family override.
        #[serde(default)] title_font_family: Option<String>,
        /// Optional per-box title font size override in DIPs (`8.0..=32.0`).
        #[serde(default)] title_font_size_dip: Option<f32>,
        /// Auto-roll up to title bar when cursor leaves, expanding on hover.
        #[serde(default)] auto_rollup: bool,
    },
    /// Update tab sort, view mode, and source rules.
    UpdateTabSettings {
        /// Target tab identifier.
        tab_id: TabId,
        /// Updated sort mode.
        sort: TabSort,
        /// Updated view mode.
        view: ViewMode,
        /// Updated source definition.
        source: TabSource,
    },
    /// Append a new tab to `box_id`.
    AddTab {
        /// Target box identifier.
        box_id: BoxId,
        /// Tab name.
        name: String,
        /// Tab source.
        source: TabSource,
    },
    /// Remove `tab_id` from `box_id` (records auto-snapshot).
    RemoveTab {
        /// Target box identifier.
        box_id: BoxId,
        /// Target tab identifier.
        tab_id: TabId,
    },
    /// Switch active tab on `box_id`.
    SetActiveTab {
        /// Target box identifier.
        box_id: BoxId,
        /// Target tab identifier.
        tab_id: TabId,
    },
    /// Rename an existing tab inside `box_id`.
    RenameTab {
        /// Target box identifier.
        box_id: BoxId,
        /// Target tab identifier.
        tab_id: TabId,
        /// Updated non-empty tab label.
        name: String,
    },
    /// Show or hide all desktop boxes without exiting `--host`.
    SetBoxesVisible {
        /// Whether boxes should be visible.
        visible: bool,
    },
    /// Toggle visibility of all desktop boxes without exiting `--host`.
    ToggleBoxesVisible,
    /// Create a default staggered desktop box and ensure boxes are visible.
    QuickCreateBox,
    /// Apply the `<= 3`-step first-run wizard preset and mark `first_run_completed = true`.
    ApplyFirstRunPreset {
        /// `true` to create canonical Media + Inbox rule boxes, `false` for single empty box.
        auto_organize: bool,
        /// Chosen theme mode.
        theme_mode: ThemeMode,
        /// Chosen locale (`"en"` or `"ar"`).
        locale: String,
    },
    /// Query live local wallpaper engine status (`M2.2`).
    GetWallpaperStatus,
    /// Manually advance to the next local slideshow image (`M2.2`).
    NextWallpaperSlide,
    /// Import local image files or folders into `[wallpaper]` (`empty` imports user Pictures folder).
    ImportWallpaperPaths {
        /// File or folder paths to import.
        paths: Vec<String>,
    },
    /// Query live custom cursor engine status (`M2.3`).
    GetCursorStatus,
    /// Import a cursor pack directory containing `pack.toml` (`M2.3`).
    ImportCursorPack {
        /// Source cursor pack directory path.
        path: String,
    },
    /// Export the active cursor pack + overrides into `dest_dir` (`M2.3`).
    ExportCursorPack {
        /// Destination parent directory (`empty` exports under `<data_dir>/cursors/exports`).
        dest_dir: String,
    },
    /// Restore Windows default per-user cursors immediately (`M2.3`).
    RestoreDefaultCursors,
    /// Query installed `.deskrtheme` bundles and revert availability (`M2.4`).
    GetThemeStatus,
    /// One-click apply a built-in or installed theme (`M2.4`).
    ApplyTheme {
        /// Target theme identifier.
        theme_id: String,
    },
    /// One-click revert to the snapshot captured before `ApplyTheme` (`M2.4`).
    RevertTheme,
    /// Import a `.deskrtheme` ZIP bundle file (`M2.4`).
    ImportThemeBundle {
        /// Source `.deskrtheme` file path.
        path: String,
    },
    /// Export current setup as a `.deskrtheme` ZIP bundle (`M2.4`).
    ExportThemeBundle {
        /// Optional output file path (`empty` writes to `<data_dir>/themes/exports/`).
        out_path: String,
    },
    /// Query live single-process widget host status (`M3`).
    GetWidgetStatus,
    /// Add one of the 4 core widgets (`Clock`, `DateCalendar`, `Notes`, `Pomodoro`) (`M3`).
    AddWidget {
        /// Core widget type to instantiate.
        kind: WidgetKind,
    },
    /// Remove a widget instance by `widget_id` (`M3`).
    RemoveWidget {
        /// Target widget identifier.
        widget_id: WidgetId,
    },
    /// Start/pause, reset, or skip a Pomodoro widget (`M3`).
    PomodoroControl {
        /// Target Pomodoro widget identifier.
        widget_id: WidgetId,
        /// Control operation.
        action: crate::messages_summary::PomodoroIpcAction,
    },
    /// Import an RFC 5545 `.ics` file into a `DateCalendar` widget (`M3`).
    ImportCalendarIcs {
        /// Target `DateCalendar` widget identifier.
        widget_id: WidgetId,
        /// Path to `.ics` file on disk.
        path: String,
    },
    /// Start verified WinHTTP background download of an online catalog asset into `%LOCALAPPDATA%`.
    DownloadOnlineCatalogAsset {
        /// Stable asset ID from `assets/catalog/online_catalog.json`.
        asset_id: String,
    },
    /// Query progress of active and recent online catalog downloads.
    GetCatalogDownloadStatus,
    /// Toggle 1-click "Peek Native Tray" revealing Windows' native `Shell_TrayWnd` notification area.
    TogglePeekNativeTray,
    /// Open or toggle Deskr's zero-injection Direct2D Start Launcher surface.
    OpenDeskrStartMenu,
    /// Extract perceptual OKLab accent & light/dark theme from the active wallpaper and apply it.
    ExtractWallpaperAccent,
    /// Reset all OS personalization settings (Theme, Accent, Taskbar, Start Menu, Desktop Icons) to `InitialSetting`.
    ResetPersonalizationInitial,
    /// Clear the 30-second 2-crash XAML styler kill-switch (`xaml_styler_safe_disabled`) and resume styling.
    ReenableXamlStyler,
    /// Request graceful `--host` shutdown.
    Shutdown,
}

/// Phase 1 IPC responses returned by `--host`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum IpcResponse {
    /// Handshake acknowledgement from `--host`.
    Welcome {
        /// Negotiated server protocol version.
        server_version: u32,
        /// Host OS PID.
        host_pid: u32,
        /// Whether host is running in Safe Mode.
        safe_mode: bool,
    },
    /// Health probe acknowledgement.
    Pong,
    /// Host runtime status.
    HostStatus(HostStatusInfo),
    /// Diagnostic metadata.
    Diagnostics(DiagnosticsInfo),
    /// PII-scrubbed plain-text diagnostic report.
    DiagnosticReport {
        /// Formatted report text.
        text: String,
    },
    /// Current desktop boxes.
    Boxes(Vec<BoxSummary>),
    /// Box creation confirmation.
    BoxCreated {
        /// Newly assigned box ID.
        box_id: BoxId,
        /// Default tab ID inside the new box.
        tab_id: TabId,
    },
    /// Missing-item cleanup summary.
    CleanedMissing {
        /// Pre-cleanup automatic snapshot ID.
        snapshot_id: SnapshotId,
        /// Number of missing items removed.
        removed_count: usize,
    },
    /// Snapshot creation confirmation.
    SnapshotCreated {
        /// Created snapshot ID.
        snapshot_id: SnapshotId,
    },
    /// Retained snapshots list.
    Snapshots(Vec<SnapshotSummary>),
    /// Active `Config` returned by [`IpcRequest::GetConfig`].
    Config(Box<Config>),
    /// Box and tab details returned by [`IpcRequest::GetBoxDetails`].
    BoxDetails(BoxDetailsInfo),
    /// Tab creation confirmation.
    TabCreated {
        /// Newly assigned tab ID.
        tab_id: TabId,
    },
    /// Live wallpaper engine status (`M2.2`).
    WallpaperStatus(WallpaperStatusInfo),
    /// Live custom cursor engine status (`M2.3`).
    CursorStatus(crate::messages_summary::CursorStatusInfo),
    /// Confirmation of an exported cursor pack folder (`M2.3`).
    CursorPackExported {
        /// Exported directory path on disk.
        path: String,
    },
    /// Live theme status (`M2.4`).
    ThemeStatus(crate::messages_summary::ThemeStatusInfo),
    /// Confirmation of an exported `.deskrtheme` bundle (`M2.4`).
    ThemeExported {
        /// Exported `.deskrtheme` path on disk.
        path: String,
    },
    /// Live single-process widget host status (`M3`).
    WidgetStatus(crate::messages_summary::WidgetStatusInfo),
    /// Current online catalog download statuses.
    CatalogDownloads(Vec<CatalogDownloadProgress>),
    /// Generic success acknowledgement.
    Ack,
    /// Structured command error.
    Error {
        /// Machine-readable error category.
        code: IpcErrorCode,
        /// Human-readable description.
        message: String,
    },
}

/// Asynchronous notifications pushed by `--host` to connected clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpcEvent {
    /// Configuration files were reloaded.
    ConfigReloaded {
        /// Whether locale or RTL direction changed.
        locale_changed: bool,
    },
    /// Workspace boxes, tabs, or items changed.
    WorkspaceChanged,
    /// Host entered Safe Mode after repeated crashes.
    SafeModeEntered {
        /// Observed crash count in the sliding window.
        crash_count: u32,
    },
    /// On-demand online catalog download progressed, completed, or failed.
    CatalogDownloadUpdated(CatalogDownloadProgress),
}
