use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};

use deskr_core::{
    BoxPlacement, DesktopDocument, IconSourceKey, ItemKind, ItemMetadata, RectDip,
    normalize_path_key,
};
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_features::watcher_coalescer::CoalescedWatchBatch;
use deskr_platform::{
    DesktopFolders, DirectoryScanner, DirectoryWatchHandle, FileWatcher, KnownFolder,
    PlatformError, ScanOptions, ScannedEntry, WatchConfig, WatchEvent, WatchEventSink,
};

#[derive(Default)]
struct MockState {
    entries: BTreeMap<String, ScannedEntry>,
    sinks: BTreeMap<String, Box<dyn WatchEventSink>>,
}

pub struct MockFs {
    folders: DesktopFolders,
    state: Arc<Mutex<MockState>>,
}

impl MockFs {
    pub fn new(user: &str, public: Option<&str>) -> Self {
        Self {
            folders: DesktopFolders {
                user_desktop: PathBuf::from(user),
                public_desktop: public.map(PathBuf::from),
            },
            state: Arc::new(Mutex::new(MockState::default())),
        }
    }

    pub fn put_file(&self, path: &str, file_id: u128, size: u64, mtime: u64) {
        let entry = make_entry(path, file_id, size, mtime);
        if let Ok(mut guard) = self.state.lock() {
            guard.entries.insert(normalize_path_key(path), entry);
        }
    }

    pub fn put_path_file(&self, path: &str, size: u64, mtime: u64) {
        let mut entry = make_entry(path, 0, size, mtime);
        entry.source = IconSourceKey::Path(path.to_owned());
        if let Ok(mut guard) = self.state.lock() {
            guard.entries.insert(normalize_path_key(path), entry);
        }
    }

    pub fn remove_file(&self, path: &str) {
        if let Ok(mut guard) = self.state.lock() {
            guard.entries.remove(&normalize_path_key(path));
        }
    }

    pub fn emit(&self, root: &str, events: Vec<WatchEvent>) {
        if let Ok(mut guard) = self.state.lock()
            && let Some(sink) = guard.sinks.get_mut(&normalize_path_key(root))
        {
            sink.on_events(events);
        }
    }
}

pub fn make_entry(path: &str, file_id: u128, size: u64, mtime: u64) -> ScannedEntry {
    let pb = PathBuf::from(path);
    let trimmed = path.trim_end_matches(['/', '\\']);
    let name = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_owned();
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    ScannedEntry {
        path: pb,
        file_name: name,
        extension: ext.clone(),
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id,
        },
        kind: ItemKind::File,
        metadata: ItemMetadata {
            size_bytes: size,
            item_type: ext,
            created_epoch_secs: mtime,
            modified_epoch_secs: mtime,
            added_epoch_secs: 0,
            usage_count: 0,
        },
        is_hidden: false,
        is_system: false,
        is_directory: false,
    }
}

pub fn test_placement() -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 10.0,
            y: 10.0,
            width: 320.0,
            height: 240.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

pub fn wait_batches(coord: &PortalInboxCoordinator) -> Vec<CoalescedWatchBatch> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        let batches = coord.poll_batches();
        if !batches.is_empty() {
            return batches;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    Vec::new()
}

pub fn first_tab_names(doc: &DesktopDocument) -> Vec<String> {
    doc.state().boxes[0].tabs[0]
        .item_ids
        .iter()
        .map(|id| doc.state().items[id].display_name.clone())
        .collect()
}

struct MockHandle {
    root: PathBuf,
    recursive: bool,
    state: Arc<Mutex<MockState>>,
}

impl DirectoryWatchHandle for MockHandle {
    fn root(&self) -> &Path {
        &self.root
    }

    fn is_recursive(&self) -> bool {
        self.recursive
    }

    fn stop(self: Box<Self>) -> Result<(), PlatformError> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| PlatformError::OperationFailed("lock poisoned".into()))?;
        guard
            .sinks
            .remove(&normalize_path_key(&self.root.to_string_lossy()));
        Ok(())
    }
}

impl FileWatcher for MockFs {
    fn watch(
        &self,
        config: WatchConfig,
        sink: Box<dyn WatchEventSink>,
    ) -> Result<Box<dyn DirectoryWatchHandle>, PlatformError> {
        let key = normalize_path_key(&config.root.to_string_lossy());
        self.state
            .lock()
            .map_err(|_| PlatformError::OperationFailed("lock poisoned".into()))?
            .sinks
            .insert(key, sink);
        Ok(Box::new(MockHandle {
            root: config.root,
            recursive: config.recursive,
            state: Arc::clone(&self.state),
        }))
    }
}

impl DirectoryScanner for MockFs {
    fn desktop_folders(&self) -> Result<DesktopFolders, PlatformError> {
        Ok(self.folders.clone())
    }

    fn known_folder(&self, folder: KnownFolder) -> Result<PathBuf, PlatformError> {
        match folder {
            KnownFolder::UserDesktop => Ok(self.folders.user_desktop.clone()),
            KnownFolder::PublicDesktop => self
                .folders
                .public_desktop
                .clone()
                .ok_or(PlatformError::Unsupported("none")),
            KnownFolder::Pictures => Ok(PathBuf::from(r"C:\Pictures")),
            KnownFolder::Videos => Ok(PathBuf::from(r"C:\Videos")),
        }
    }

    fn scan_directory(
        &self,
        root: &Path,
        options: ScanOptions,
    ) -> Result<Vec<ScannedEntry>, PlatformError> {
        let root_norm = normalize_path_key(&root.to_string_lossy());
        let guard = self
            .state
            .lock()
            .map_err(|_| PlatformError::OperationFailed("lock poisoned".into()))?;
        Ok(guard
            .entries
            .values()
            .filter(|e| {
                let p = normalize_path_key(&e.path.to_string_lossy());
                p.strip_prefix(&root_norm)
                    .and_then(|r| r.strip_prefix('/'))
                    .is_some_and(|rel| !rel.is_empty() && (options.recursive || !rel.contains('/')))
            })
            .cloned()
            .collect())
    }

    fn inspect_entry(
        &self,
        path: &Path,
        _options: ScanOptions,
    ) -> Result<Option<ScannedEntry>, PlatformError> {
        let guard = self
            .state
            .lock()
            .map_err(|_| PlatformError::OperationFailed("lock poisoned".into()))?;
        Ok(guard
            .entries
            .get(&normalize_path_key(&path.to_string_lossy()))
            .cloned())
    }
}
