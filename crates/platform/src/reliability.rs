//! Reliability traits: single-instance lock, IPC framing transport, crash history, clipboard, metadata.

use std::path::PathBuf;
use std::sync::mpsc;

use deskr_core::CrashHistory;

use crate::PlatformError;

/// RAII guard holding the active single-instance lock until dropped.
pub trait SingleInstanceGuard: Send {}

/// Result of attempting to acquire the `--host` single-instance lock.
pub enum SingleInstanceOutcome {
    /// Current process acquired ownership of the single-instance lock.
    Acquired(Box<dyn SingleInstanceGuard>),
    /// Another `--host` instance for this user/session already holds the lock.
    AlreadyRunning,
}

/// Acquires a per-user, per-session single-instance lock (`Local\deskr-host-<sid>`).
pub trait SingleInstanceLock {
    /// Attempts to acquire `name` immediately without blocking.
    fn try_acquire(&self, name: &str) -> Result<SingleInstanceOutcome, PlatformError>;
}

/// Pending incoming raw IPC frame paired with its response channel.
pub struct PendingIpcFrame {
    /// Server-assigned connection identifier.
    pub client_id: u64,
    /// Raw length-prefixed `[u32 LE][JSON]` frame or JSON payload bytes.
    pub frame_bytes: Vec<u8>,
    reply_tx: mpsc::SyncSender<Vec<u8>>,
    wake_server: Box<dyn Fn() + Send>,
}

impl PendingIpcFrame {
    /// Constructs a pending frame paired with its response channel and server wake hook.
    #[must_use]
    pub fn new(
        client_id: u64,
        frame_bytes: Vec<u8>,
        reply_tx: mpsc::SyncSender<Vec<u8>>,
        wake_server: Box<dyn Fn() + Send>,
    ) -> Self {
        Self {
            client_id,
            frame_bytes,
            reply_tx,
            wake_server,
        }
    }

    /// Sends the encoded response frame back to the client and wakes the IPC server thread.
    pub fn respond(self, response_frame_bytes: Vec<u8>) -> Result<(), PlatformError> {
        self.reply_tx
            .send(response_frame_bytes)
            .map_err(|_| PlatformError::OperationFailed("IPC client disconnected".into()))?;
        (self.wake_server)();
        Ok(())
    }
}

/// Event-driven IPC server transport owned by `--host`.
pub trait IpcServer {
    /// Drains all currently queued incoming IPC frames without blocking.
    fn drain_frames(&mut self) -> Vec<PendingIpcFrame>;

    /// Broadcasts an encoded event frame to all connected persistent clients.
    fn broadcast_event_frame(&mut self, event_frame_bytes: Vec<u8>) -> Result<(), PlatformError>;
}

/// Synchronous IPC client transport used by `--center`, `--restore-defaults`, and duplicate `--host`.
pub trait IpcClient {
    /// Sends an encoded request frame and blocks for the corresponding encoded response frame.
    fn send_and_recv_frame(&mut self, request_frame_bytes: &[u8])
    -> Result<Vec<u8>, PlatformError>;

    /// Non-blocking poll for any unsolicited event frame buffered during prior exchanges.
    fn try_recv_event_frame(&mut self) -> Result<Option<Vec<u8>>, PlatformError>;
}

/// Persistent store for [`CrashHistory`] (`crash_history.json` + `.bak`).
pub trait CrashHistoryStore {
    /// Loads crash history with `.bak` recovery, returning `CrashHistory::new()` if absent.
    fn load_recoverable(&self) -> Result<CrashHistory, PlatformError>;

    /// Atomically persists `history` and updates its `.bak` sibling.
    fn save(&self, history: &CrashHistory) -> Result<(), PlatformError>;
}

/// File-backed [`CrashHistoryStore`] using [`CrashHistory::load_with_recovery`] and [`CrashHistory::save_atomic`].
#[derive(Debug, Clone)]
pub struct JsonCrashHistoryStore {
    path: PathBuf,
}

impl JsonCrashHistoryStore {
    /// Creates a store targeting `path` (`StoragePaths::crash_history_json`).
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns the path of `crash_history.json`.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl CrashHistoryStore for JsonCrashHistoryStore {
    fn load_recoverable(&self) -> Result<CrashHistory, PlatformError> {
        CrashHistory::load_with_recovery(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("crash history load error: {e}")))
    }

    fn save(&self, history: &CrashHistory) -> Result<(), PlatformError> {
        history
            .save_atomic(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("crash history save error: {e}")))
    }
}

/// OS clipboard text writer for copying diagnostic reports.
pub trait Clipboard {
    /// Replaces the OS clipboard contents with UTF-8 `text`.
    fn set_text(&self, text: &str) -> Result<(), PlatformError>;
}

/// Current-user security identifier and OS build metadata probe.
pub trait SystemMetadata {
    /// Returns the current process user's SID string (e.g., `"S-1-5-21-..."`).
    fn current_user_sid(&self) -> Result<String, PlatformError>;

    /// Returns a concise OS build string for diagnostic reports.
    fn os_build_string(&self) -> String;
}
