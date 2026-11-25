//! Platform-agnostic filesystem watching, known-folder resolution, and directory scanning contracts.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use deskr_core::{IconSourceKey, ItemKind, ItemMetadata, ItemObservation};

use crate::PlatformError;

/// Configuration for starting a directory watch via [`FileWatcher::watch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchConfig {
    /// Directory root to monitor.
    pub root: PathBuf,
    /// Whether subdirectories under [`Self::root`] are watched recursively.
    pub recursive: bool,
}

/// Filesystem change notification emitted by a [`FileWatcher`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchEvent {
    /// Entry was created at the given full path.
    Created(PathBuf),
    /// Entry metadata or contents were modified at the given full path.
    Modified(PathBuf),
    /// Entry was deleted or moved out of the watched scope.
    Removed(PathBuf),
    /// Entry was renamed or moved within the watched scope.
    Renamed {
        /// Previous full path.
        old_path: PathBuf,
        /// New full path.
        new_path: PathBuf,
    },
    /// Watcher notification buffer overflowed or the root became invalid; callers must rescan.
    OverflowRescanRequired,
}

/// Sink receiving batched [`WatchEvent`] notifications from a directory watcher thread.
pub trait WatchEventSink: Send {
    /// Delivers a non-empty batch of filesystem events.
    fn on_events(&mut self, events: Vec<WatchEvent>);
}

/// [`WatchEventSink`] forwarding events to an [`mpsc::Sender`] with an optional UI wakeup callback.
pub struct ChannelWatchSink {
    tx: mpsc::Sender<WatchEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl ChannelWatchSink {
    /// Creates a sink delivering events into `tx` and optionally invoking `wakeup` per batch.
    #[must_use]
    pub fn new(tx: mpsc::Sender<WatchEvent>, wakeup: Option<Arc<dyn Fn() + Send + Sync>>) -> Self {
        Self { tx, wakeup }
    }
}

impl WatchEventSink for ChannelWatchSink {
    fn on_events(&mut self, events: Vec<WatchEvent>) {
        if events.is_empty() {
            return;
        }
        let mut delivered = false;
        for event in events {
            if self.tx.send(event).is_err() {
                return;
            }
            delivered = true;
        }
        if delivered && let Some(wake) = &self.wakeup {
            wake();
        }
    }
}

/// Active directory watch subscription stopped on explicit [`Self::stop`] or [`Drop`].
pub trait DirectoryWatchHandle: Send {
    /// Returns the watched root directory path.
    fn root(&self) -> &Path;

    /// Returns whether subdirectories are monitored recursively.
    fn is_recursive(&self) -> bool;

    /// Cancels OS watching, joins the background watcher thread, and releases handles.
    fn stop(self: Box<Self>) -> Result<(), PlatformError>;
}

/// OS directory change-notification provider (`ReadDirectoryChangesW` on Windows).
pub trait FileWatcher: Send + Sync {
    /// Starts watching `config.root` and delivers events to `sink`.
    fn watch(
        &self,
        config: WatchConfig,
        sink: Box<dyn WatchEventSink>,
    ) -> Result<Box<dyn DirectoryWatchHandle>, PlatformError>;
}

/// Resolved desktop folders monitored for inbox rule routing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopFolders {
    /// Current user's desktop folder (`FOLDERID_Desktop`).
    pub user_desktop: PathBuf,
    /// Shared Public Desktop folder (`FOLDERID_PublicDesktop`), if present.
    pub public_desktop: Option<PathBuf>,
}

/// Standard OS user/public folders resolved without hardcoding localized paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    /// Current user's desktop (`FOLDERID_Desktop`).
    UserDesktop,
    /// Public desktop shared across users (`FOLDERID_PublicDesktop`).
    PublicDesktop,
    /// Current user's Pictures library (`FOLDERID_Pictures`).
    Pictures,
    /// Current user's Videos library (`FOLDERID_Videos`).
    Videos,
}

/// Filtering options controlling directory scanning and single-entry inspection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScanOptions {
    /// Descend recursively into subdirectories (skipping reparse-point loops).
    pub recursive: bool,
    /// Include entries marked hidden (`FILE_ATTRIBUTE_HIDDEN`).
    pub include_hidden: bool,
    /// Include entries marked system (`FILE_ATTRIBUTE_SYSTEM`, e.g. `desktop.ini`).
    pub include_system: bool,
}

/// OS filesystem entry enriched with attributes and [`deskr_core`] metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedEntry {
    /// Full entry path.
    pub path: PathBuf,
    /// Entry filename without parent directory.
    pub file_name: String,
    /// Lowercase file extension without leading `.` (empty for directories or extensionless files).
    pub extension: String,
    /// Persistent file identity or path fallback.
    pub source: IconSourceKey,
    /// Coarse item kind.
    pub kind: ItemKind,
    /// Sort/rule metadata.
    pub metadata: ItemMetadata,
    /// Whether OS hidden attribute is set.
    pub is_hidden: bool,
    /// Whether OS system attribute is set.
    pub is_system: bool,
    /// Whether the entry is a directory.
    pub is_directory: bool,
}

impl ScannedEntry {
    /// Converts this OS scan entry into a platform-agnostic [`ItemObservation`].
    #[must_use]
    pub fn to_observation(&self) -> ItemObservation {
        ItemObservation {
            source: self.source.clone(),
            path: self.path.to_string_lossy().into_owned(),
            display_name: self.file_name.clone(),
            kind: self.kind,
            metadata: self.metadata.clone(),
        }
    }
}

/// Known-folder resolution and non-hydrating directory scanning contract.
pub trait DirectoryScanner: Send + Sync {
    /// Resolves User Desktop and optional Public Desktop paths.
    fn desktop_folders(&self) -> Result<DesktopFolders, PlatformError>;

    /// Resolves a specific [`KnownFolder`] path.
    fn known_folder(&self, folder: KnownFolder) -> Result<PathBuf, PlatformError>;

    /// Scans `root` according to `options`, returning visible matching entries.
    fn scan_directory(
        &self,
        root: &Path,
        options: ScanOptions,
    ) -> Result<Vec<ScannedEntry>, PlatformError>;

    /// Inspects a single `path` without hydrating cloud placeholders; returns `Ok(None)` if missing or filtered.
    fn inspect_entry(
        &self,
        path: &Path,
        options: ScanOptions,
    ) -> Result<Option<ScannedEntry>, PlatformError>;
}

/// Classifies an entry's coarse [`ItemKind`] and normalized type label from extension & directory flag.
#[must_use]
pub fn classify_entry_kind(extension: &str, is_directory: bool) -> (ItemKind, String) {
    if is_directory {
        return (ItemKind::Directory, "folder".to_owned());
    }
    let ext = extension
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    if ext.is_empty() {
        return (ItemKind::File, "file".to_owned());
    }
    let kind = match ext.as_str() {
        "lnk" | "url" => ItemKind::Shortcut,
        "exe" | "msi" | "bat" | "cmd" | "com" | "ps1" | "scr" => ItemKind::Application,
        _ => ItemKind::File,
    };
    (kind, ext)
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
