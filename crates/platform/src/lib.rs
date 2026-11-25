#![forbid(unsafe_code)]
//! Platform abstraction traits implemented by OS-specific backends.

pub mod drag_drop;
pub mod filesystem;
pub mod icons;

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

use deskr_core::{BoxId, JournalRecovery, StateJournal};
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

/// Detected desktop shell window hierarchy variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopTopology {
    /// Windows 11 24H2/26H2 raised `Progman` hosting both `SHELLDLL_DefView` and child `WorkerW`.
    Win11RaisedProgman,
    /// Classic `Progman` directly hosting `SHELLDLL_DefView` without a child `WorkerW`.
    ClassicProgman,
    /// Windows 10 split desktop where a top-level `WorkerW` hosts `SHELLDLL_DefView`.
    Win10SplitWorkerW,
}

/// Opaque window handle summary describing the active desktop shell hierarchy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopHierarchyInfo {
    /// Detected shell topology variant.
    pub topology: DesktopTopology,
    /// Active desktop root owner/host window handle (`Progman` or split `WorkerW`).
    pub desktop_root_hwnd: isize,
    /// Top-level `Progman` window handle.
    pub progman_hwnd: isize,
    /// `SHELLDLL_DefView` handle hosting the desktop icon list view.
    pub defview_hwnd: Option<isize>,
    /// `SysListView32` handle rendering native desktop icons.
    pub listview_hwnd: Option<isize>,
    /// Wallpaper `WorkerW` handle (child of `Progman` on Win11 26H2 or sibling on Win10).
    pub workerw_hwnd: Option<isize>,
}

/// Snapshot of current native desktop icon visibility and registry state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopIconState {
    /// `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\HideIcons` value.
    pub registry_hide_icons: Option<u32>,
    /// `SHELLSTATE.fHideIcons` flag reported by `SHGetSetSettings(SSF_HIDEICONS)`.
    pub shell_hide_icons: bool,
    /// Whether `SHELLDLL_DefView` currently has `WS_VISIBLE` (`IsWindowVisible`).
    pub defview_visible: bool,
    /// Whether `SysListView32` currently has `WS_VISIBLE` (`IsWindowVisible`).
    pub listview_visible: bool,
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

/// Abstract host integration for desktop surfaces and icon visibility restoration.
pub trait DesktopHost {
    /// Returns the name of the active platform backend.
    fn backend_name(&self) -> &'static str;

    /// Ensures a box surface slot is registered with the host integration layer.
    fn register_box_surface(&mut self, box_id: BoxId) -> Result<(), PlatformError>;

    /// Detects the active OS desktop shell window hierarchy.
    fn detect_desktop_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError> {
        Err(PlatformError::Unsupported(
            "desktop hierarchy detection unavailable on this backend",
        ))
    }

    /// Reads current native desktop icon visibility without modifying OS state.
    fn desktop_icon_state(&self) -> Result<DesktopIconState, PlatformError> {
        Err(PlatformError::Unsupported(
            "desktop icon inspection unavailable on this backend",
        ))
    }

    /// Sets native desktop icon visibility via the platform's reversible mechanism.
    fn set_desktop_icons_visible(&mut self, _visible: bool) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "desktop icon visibility control unavailable on this backend",
        ))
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
}

/// Zero-CPU process exit monitor used by `--guard`.
pub trait ProcessWatchdog {
    /// Blocks until the specified process ID terminates and returns its exit status.
    fn wait_for_process_exit(&self, pid: u32) -> Result<ProcessExitStatus, PlatformError>;
}

#[cfg(test)]
mod tests {
    use super::*;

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
