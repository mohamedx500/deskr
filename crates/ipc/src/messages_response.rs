//! IPC response, event, and error classification payloads.

use deskr_core::{BoxId, CatalogDownloadProgress, Config, SnapshotId, TabId};
use serde::{Deserialize, Serialize};

use crate::messages_summary::{
    BoxDetailsInfo, BoxSummary, CursorStatusInfo, DiagnosticsInfo, HostStatusInfo, SnapshotSummary,
    ThemeStatusInfo, WallpaperStatusInfo, WidgetStatusInfo,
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
    /// Active `Config` returned by [`crate::IpcRequest::GetConfig`].
    Config(Box<Config>),
    /// Box and tab details returned by [`crate::IpcRequest::GetBoxDetails`].
    BoxDetails(BoxDetailsInfo),
    /// Tab creation confirmation.
    TabCreated {
        /// Newly assigned tab ID.
        tab_id: TabId,
    },
    /// Live wallpaper engine status (`M2.2`).
    WallpaperStatus(WallpaperStatusInfo),
    /// Live custom cursor engine status (`M2.3`).
    CursorStatus(CursorStatusInfo),
    /// Confirmation of an exported cursor pack folder (`M2.3`).
    CursorPackExported {
        /// Exported directory path on disk.
        path: String,
    },
    /// Live theme status (`M2.4`).
    ThemeStatus(ThemeStatusInfo),
    /// Confirmation of an exported `.deskrtheme` bundle (`M2.4`).
    ThemeExported {
        /// Exported `.deskrtheme` path on disk.
        path: String,
    },
    /// Live single-process widget host status (`M3`).
    WidgetStatus(WidgetStatusInfo),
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
