//! Wire-protocol data types mirroring `deskr_ipc` JSON frames without workspace imports.

use serde::{Deserialize, Serialize};

pub(crate) const PROTOCOL_VERSION: u32 = 1;
pub(crate) const MAX_FRAME_BYTES: u32 = 1_048_576;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BoxId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SnapshotId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct RectDip {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct BoxPlacement {
    pub monitor_id: String,
    pub rect_dip: RectDip,
    pub z_order: u32,
    pub frozen: bool,
    pub rolled_up: bool,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ClientMode {
    Center,
    Guard,
    Cli,
    Worker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CleanupScope {
    AllMissing,
    Box(BoxId),
    Tab(TabId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum DestructiveAction {
    DeleteBox,
    BulkCleanup,
    ResetRules,
    ResetLayout,
    RestoreSnapshot,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum SnapshotKind {
    Named { name: String },
    AutoBeforeDestructive { reason: DestructiveAction },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct BoxSummary {
    pub id: BoxId,
    pub title: String,
    pub active_tab: TabId,
    pub tab_count: usize,
    pub item_count: usize,
    pub placement: Option<BoxPlacement>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SnapshotSummary {
    pub id: SnapshotId,
    pub created_epoch_secs: u64,
    pub kind: SnapshotKind,
    pub box_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HostStatusInfo {
    pub host_pid: u32,
    pub safe_mode: bool,
    pub locale: String,
    pub desktop_icons_hidden: bool,
    pub box_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DiagnosticsInfo {
    pub version: String,
    pub is_portable: bool,
    pub data_dir: String,
    pub logs_dir: String,
    pub last_config_error: Option<String>,
    pub last_store_notice: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum IpcErrorCode {
    VersionMismatch,
    NotFound,
    BoxFrozen,
    Validation,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum IpcPayload {
    Request(IpcRequest),
    Response(IpcResponse),
    Event(serde_json::Value),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum IpcRequest {
    Hello {
        client_version: u32,
        min_supported_version: u32,
        client_mode: ClientMode,
        pid: u32,
    },
    Ping,
    GetHostStatus,
    GetDiagnostics,
    ListBoxes,
    CreateBox {
        title: String,
        placement: BoxPlacement,
    },
    UpdateBoxLayout {
        box_id: BoxId,
        placement: BoxPlacement,
    },
    DeleteBox {
        box_id: BoxId,
    },
    CleanupMissingItems {
        scope: CleanupScope,
    },
    CreateSnapshot {
        name: String,
    },
    ListSnapshots,
    RestoreSnapshot {
        snapshot_id: SnapshotId,
    },
    ReloadConfig,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum IpcResponse {
    Welcome {
        server_version: u32,
        host_pid: u32,
        safe_mode: bool,
    },
    Pong,
    HostStatus(HostStatusInfo),
    Diagnostics(DiagnosticsInfo),
    Boxes(Vec<BoxSummary>),
    BoxCreated {
        box_id: BoxId,
        tab_id: TabId,
    },
    CleanedMissing {
        snapshot_id: SnapshotId,
        removed_count: usize,
    },
    SnapshotCreated {
        snapshot_id: SnapshotId,
    },
    Snapshots(Vec<SnapshotSummary>),
    Ack,
    Error {
        code: IpcErrorCode,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct IpcEnvelope {
    pub version: u32,
    pub request_id: u64,
    pub payload: IpcPayload,
}

/// Default valid placement helper for IPC `CreateBox` calls.
pub(crate) fn default_placement(x: f32, y: f32, frozen: bool) -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".to_owned(),
        rect_dip: RectDip {
            x,
            y,
            width: 360.0,
            height: 420.0,
        },
        z_order: 0,
        frozen,
        rolled_up: false,
        visible: true,
    }
}
