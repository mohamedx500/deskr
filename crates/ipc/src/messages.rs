//! Phase 1 IPC message payloads, summaries, and handshake contracts.

use deskr_core::{
    BoxId, BoxPlacement, CleanupScope, Config, SnapshotId, SnapshotKind, TabId, TabSort, TabSource,
    ThemeMode, TitleVisibility, ViewMode,
};
use serde::{Deserialize, Serialize};

/// Role of the process connecting to `--host` over the named pipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClientMode {
    /// On-demand `--center` Control Center UI.
    Center,
    /// Watchdog `--guard` process.
    Guard,
    /// One-shot CLI command (`--restore-defaults`, `ext ...`).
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

/// Full box and tab settings returned by [`IpcRequest::GetBoxDetails`].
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
}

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
    /// Update box title, freeze, title visibility, and opacity settings.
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
    /// Show or hide all desktop boxes without exiting `--host`.
    SetBoxesVisible {
        /// Whether boxes should be visible.
        visible: bool,
    },
    /// Apply the `<= 3`-step first-run wizard preset and mark `first_run_completed = true`.
    ApplyFirstRunPreset {
        /// `true` to create canonical Media + Inbox rule boxes, `false` for single empty box.
        auto_organize: bool,
        /// Chosen theme mode.
        theme_mode: ThemeMode,
        /// Chosen locale (`"en"` or `"ar"`).
        locale: String,
    },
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
}
