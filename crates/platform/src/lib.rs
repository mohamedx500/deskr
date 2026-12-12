#![forbid(unsafe_code)]
//! Platform abstraction traits implemented by OS-specific backends.

pub mod catalog_download;
pub mod catalog_trust;
pub mod cursors;
pub mod desktop;
pub mod drag_drop;
pub mod filesystem;
pub mod icons;
pub mod input;
pub mod personalization;
pub mod reliability;
pub mod shell_ops;
pub mod tray_hotkeys;
pub mod updater;
pub mod visual;
pub mod wallpaper;

pub use catalog_download::CatalogDownloader;
pub use catalog_trust::{
    CatalogSignatureVerifier, PinnedCatalogKey, verify_signed_catalog_manifest,
};
pub use cursors::CursorManager;
pub use desktop::{
    DesktopHierarchyInfo, DesktopHost, DesktopIconState, DesktopLifecycleEvent,
    DesktopSessionProbe, DesktopSurfaceOps, DesktopTopology, MonitorTopologyProvider,
    SettingChangeKind,
};
pub use drag_drop::{
    DragDropEvent, DragDropHost, DragModifiers, DragOutOutcome, DragPayload, DropEffect,
    DropEffectMask, DropFeedback, DropTargetHandler, DropTargetHit, negotiate_drop_effect,
};
pub use filesystem::{
    ChannelWatchSink, DesktopFolders, DirectoryScanner, DirectoryWatchHandle, FileWatcher,
    KnownFolder, ScanOptions, ScannedEntry, WatchConfig, WatchEvent, WatchEventSink,
    classify_entry_kind,
};
pub use icons::{DecodedBitmap, IconProvider, IconRequest, IconRequestKind, IconSourceKey};
pub use input::{HostInputEvent, KeyModifiers, MouseButton, VirtualKey};
pub use personalization::PersonalizationManager;
pub use reliability::{
    Clipboard, CrashHistoryStore, IpcClient, IpcServer, JsonCrashHistoryStore, PendingIpcFrame,
    SingleInstanceGuard, SingleInstanceLock, SingleInstanceOutcome, SystemMetadata,
};
pub use shell_ops::{ShellExecutor, ShellFileOps};
pub use tray_hotkeys::{
    AutostartBackend, AutostartManager, AutostartStatus, HotkeyHost, TrayCommand, TrayHost,
    TrayMenuLabels,
};
pub use updater::{
    ReleaseUpdateClient, VerifiedUpdateOutcome, check_signed_release,
    check_signed_release_store_aware, verify_manifest_text,
};
pub use visual::{OsVisualPreferences, VisualPreferencesProvider};
pub use wallpaper::{
    LivePlaybackState, LiveWallpaperEngine, LiveWallpaperSpec, MonitorWallpaperInfo, PreblurCodec,
    PreblurJobSpec, WallpaperManager, WallpaperPauseProbe, WallpaperPosition, WallpaperQuery,
};

use deskr_core::{JournalRecovery, RecoveryActor, StateJournal};
use thiserror::Error;

/// Errors returned by platform backend implementations.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlatformError {
    /// Requested capability is not implemented on the current platform.
    #[error("platform capability unavailable: {0}")]
    Unsupported(&'static str),
    /// Underlying OS call failed with a contextual message.
    #[error("platform operation failed: {0}")]
    OperationFailed(String),
}

/// Exit status reported by [`ProcessWatchdog::wait_for_process_exit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessExitStatus {
    /// Process exit code reported by the OS (`0` indicates clean exit).
    pub exit_code: u32,
}

impl ProcessExitStatus {
    /// Returns `true` when the monitored process exited with code `0`.
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        self.exit_code == 0
    }
}

/// Outcome of waiting on both the `--host` process handle and clean-shutdown event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogWaitOutcome {
    /// `--host` signaled the clean-exit event prior to or alongside exiting.
    CleanExitEventSignaled,
    /// Monitored `--host` process exited without signaling the clean-exit event.
    ProcessExited(ProcessExitStatus),
}

/// Accessible UI Automation role exposed by a top-level `deskr` surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccessibleSurfaceRole {
    /// Desktop Box surface (`UIA_GroupControlTypeId`).
    #[default]
    DesktopBox,
    /// Single-process Core Widget surface (`UIA_PaneControlTypeId`).
    DesktopWidget,
    /// On-demand Control Center window (`UIA_WindowControlTypeId`).
    ControlCenter,
}

/// Surface composition and alpha presentation strategy for a desktop-layer window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SurfacePresentationMode {
    /// Classic `WS_EX_LAYERED` surface updated via `UpdateLayeredWindow` / `UpdateLayeredWindowIndirect`.
    #[default]
    LayeredBitmap,
    /// `WS_EX_NOREDIRECTIONBITMAP` surface presented via DirectComposition (`IDCompositionSurface`).
    DirectComposition,
}

/// Honest OS-reported memory, CPU time, and GPU utilization snapshot for a process.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProcessMetricsSnapshot {
    /// Total process working set in bytes.
    pub working_set_bytes: u64,
    /// Private (non-shared) working set in bytes.
    pub private_working_set_bytes: u64,
    /// Committed private bytes (`PrivateUsage` / pagefile commit).
    pub commit_bytes: u64,
    /// Kernel-mode CPU time accumulated in 100-nanosecond intervals.
    pub kernel_time_100ns: u64,
    /// User-mode CPU time accumulated in 100-nanosecond intervals.
    pub user_time_100ns: u64,
    /// GPU engine utilization percentage (`0.0..=100.0`).
    pub gpu_util_pct: f64,
}

impl ProcessMetricsSnapshot {
    /// Returns combined kernel + user CPU time in 100-nanosecond intervals.
    #[must_use]
    pub const fn total_cpu_time_100ns(&self) -> u64 {
        self.kernel_time_100ns.saturating_add(self.user_time_100ns)
    }
}

/// Abstract journaled state restorer used by `--guard`, `--host`, and `--restore-defaults`.
pub trait JournalStore {
    /// Loads the persisted session journal, returning `Ok(None)` when absent.
    fn load(&self) -> Result<Option<StateJournal>, PlatformError>;

    /// Atomically persists the provided session journal.
    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError>;

    /// Marks the existing journal as cleanly exited (`clean_exit = true`).
    fn mark_clean(&self) -> Result<(), PlatformError>;

    /// Restores all journaled OS desktop and cursor settings to their pre-launch values.
    fn restore_defaults(&self) -> Result<(), PlatformError>;

    /// Loads the session journal with `.bak` fallback and corrupt-file quarantine.
    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        Ok(match self.load()? {
            Some(journal) => JournalRecovery::Loaded(journal),
            None => JournalRecovery::Missing,
        })
    }

    /// Restores desktop icons if hidden while `HideIcons == 0` and no valid journal exists.
    fn recover_orphaned_icons(&self) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Acquires an exclusive cross-process journal lock (handling `WAIT_ABANDONED` cleanly).
    fn acquire_lock(&self) -> Result<Box<dyn SingleInstanceGuard>, PlatformError> {
        struct NoopJournalLock;
        impl SingleInstanceGuard for NoopJournalLock {}
        Ok(Box::new(NoopJournalLock))
    }

    /// Replays journal restoration for `actor`, returning `Ok(false)` if fenced out or already clean.
    fn restore_for_actor(
        &self,
        _actor: RecoveryActor,
        _expected_pid: Option<u32>,
        _expected_session_id: Option<u64>,
    ) -> Result<bool, PlatformError> {
        self.restore_defaults().map(|()| true)
    }
}

/// Zero-CPU process exit monitor used by `--guard`.
pub trait ProcessWatchdog {
    /// Blocks until the specified process ID terminates and returns its exit status.
    fn wait_for_process_exit(&self, pid: u32) -> Result<ProcessExitStatus, PlatformError>;

    /// Blocks at 0% CPU until either `clean_event_name` signals or `pid` terminates.
    fn wait_for_exit_or_event(
        &self,
        pid: u32,
        _clean_event_name: Option<&str>,
    ) -> Result<WatchdogWaitOutcome, PlatformError> {
        self.wait_for_process_exit(pid)
            .map(WatchdogWaitOutcome::ProcessExited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::BoxId;

    struct MockHost;

    impl DesktopHost for MockHost {
        fn backend_name(&self) -> &'static str {
            "mock"
        }

        fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
            Ok(())
        }
    }

    #[test]
    fn mock_host_registers_box_surface() {
        let mut host = MockHost;
        assert_eq!(host.backend_name(), "mock");
        assert!(host.register_box_surface(BoxId(1)).is_ok());
        assert!(matches!(
            host.detect_desktop_hierarchy(),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(ProcessExitStatus { exit_code: 0 }.is_clean());
        assert!(!ProcessExitStatus { exit_code: 1 }.is_clean());
    }
}
