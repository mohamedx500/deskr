#![forbid(unsafe_code)]
//! Compiling Linux stub backend for `deskr-platform` (post-v1.0 target).

use std::path::{Path, PathBuf};

use deskr_core::BoxId;
use deskr_platform::{
    DecodedBitmap, DesktopFolders, DesktopHost, DirectoryScanner, DirectoryWatchHandle,
    DragDropHost, DragOutOutcome, DropEffectMask, DropTargetHandler, FileWatcher, IconProvider,
    IconRequest, IconSourceKey, KnownFolder, PlatformError, ScanOptions, ScannedEntry, WatchConfig,
    WatchEventSink,
};

/// Placeholder Linux desktop host stub returning `Unsupported` for runtime calls.
#[derive(Debug, Default)]
pub struct LinuxPlatformStub;

impl DesktopHost for LinuxPlatformStub {
    fn backend_name(&self) -> &'static str {
        "linux-stub"
    }

    fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux desktop-layer surfaces are post-v1.0",
        ))
    }
}

impl IconProvider for LinuxPlatformStub {
    fn resolve_source_key(&self, _path: &Path) -> Result<IconSourceKey, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux icon source resolution is post-v1.0",
        ))
    }

    fn extract_icon(&self, _req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux shell icon extraction is post-v1.0",
        ))
    }
}

impl DragDropHost for LinuxPlatformStub {
    fn register_drop_target(
        &mut self,
        _hwnd: isize,
        _handler: Box<dyn DropTargetHandler>,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux drag-and-drop is post-v1.0",
        ))
    }

    fn revoke_drop_target(&mut self, _hwnd: isize) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux drag-and-drop is post-v1.0",
        ))
    }

    fn start_file_drag(
        &mut self,
        _paths: &[PathBuf],
        _allowed: DropEffectMask,
    ) -> Result<DragOutOutcome, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux drag-and-drop is post-v1.0",
        ))
    }
}

impl FileWatcher for LinuxPlatformStub {
    fn watch(
        &self,
        _config: WatchConfig,
        _sink: Box<dyn WatchEventSink>,
    ) -> Result<Box<dyn DirectoryWatchHandle>, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux filesystem watching is post-v1.0",
        ))
    }
}

impl DirectoryScanner for LinuxPlatformStub {
    fn desktop_folders(&self) -> Result<DesktopFolders, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux desktop folder resolution is post-v1.0",
        ))
    }

    fn known_folder(&self, _folder: KnownFolder) -> Result<PathBuf, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux known-folder resolution is post-v1.0",
        ))
    }

    fn scan_directory(
        &self,
        _root: &Path,
        _options: ScanOptions,
    ) -> Result<Vec<ScannedEntry>, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux directory scanning is post-v1.0",
        ))
    }

    fn inspect_entry(
        &self,
        _path: &Path,
        _options: ScanOptions,
    ) -> Result<Option<ScannedEntry>, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux directory entry inspection is post-v1.0",
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use deskr_platform::{ChannelWatchSink, IconRequestKind};

    #[test]
    fn linux_stub_reports_unsupported() {
        let mut host = LinuxPlatformStub;
        assert_eq!(host.backend_name(), "linux-stub");
        assert!(matches!(
            host.register_box_surface(BoxId(1)),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.resolve_source_key(Path::new("/tmp/test")),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.extract_icon(&IconRequest {
                path: PathBuf::from("/tmp/test"),
                source_hint: None,
                target_px: 48,
                kind: IconRequestKind::IconOrThumbnail,
                crop_square: false,
            }),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.revoke_drop_target(1),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.start_file_drag(&[], DropEffectMask::ALL),
            Err(PlatformError::Unsupported(_))
        ));
        let (tx, _rx) = mpsc::channel();
        assert!(matches!(
            host.watch(
                WatchConfig {
                    root: PathBuf::from("/tmp"),
                    recursive: false,
                },
                Box::new(ChannelWatchSink::new(tx, None)),
            ),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.desktop_folders(),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.known_folder(KnownFolder::Pictures),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.scan_directory(Path::new("/tmp"), ScanOptions::default()),
            Err(PlatformError::Unsupported(_))
        ));
        assert!(matches!(
            host.inspect_entry(Path::new("/tmp/test"), ScanOptions::default()),
            Err(PlatformError::Unsupported(_))
        ));
    }
}
