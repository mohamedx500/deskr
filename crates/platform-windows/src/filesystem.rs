//! Windows known-folder resolution and non-hydrating directory enumeration.

use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use deskr_core::{ItemMetadata, normalize_path_key};
use deskr_platform::{
    DesktopFolders, DirectoryScanner, IconProvider, KnownFolder, PlatformError, ScanOptions,
    ScannedEntry, classify_entry_kind,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_SYSTEM,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Pictures, FOLDERID_PublicDesktop, FOLDERID_Videos,
    KNOWN_FOLDER_FLAG, SHGetKnownFolderPath,
};

use crate::icon_extract::WindowsIconProvider;
use crate::win32_raii::CoTaskMemGuard;

const MAX_SCAN_DEPTH: usize = 32;
const FILETIME_UNIX_EPOCH_SECS: u64 = 11_644_473_600;

/// Windows implementation of [`DirectoryScanner`] using `SHGetKnownFolderPath` and `symlink_metadata`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsFilesystem;

impl WindowsFilesystem {
    /// Converts a Windows 100ns FILETIME value into Unix epoch seconds.
    #[must_use]
    pub const fn filetime_to_unix_secs(ft_100ns: u64) -> u64 {
        (ft_100ns / 10_000_000).saturating_sub(FILETIME_UNIX_EPOCH_SECS)
    }

    fn build_entry(
        path: &Path,
        meta: &fs::Metadata,
        options: ScanOptions,
    ) -> Result<Option<ScannedEntry>, PlatformError> {
        let attrs = meta.file_attributes();
        let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
        let is_system = (attrs & FILE_ATTRIBUTE_SYSTEM.0) != 0;
        if (is_hidden && !options.include_hidden) || (is_system && !options.include_system) {
            return Ok(None);
        }

        let is_directory = meta.is_dir() || (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if file_name.is_empty() {
            return Ok(None);
        }

        let raw_ext = if is_directory {
            String::new()
        } else {
            path.extension()
                .map(|e| e.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default()
        };
        let (kind, item_type) = classify_entry_kind(&raw_ext, is_directory);
        let source = WindowsIconProvider.resolve_source_key(path)?;

        let metadata = ItemMetadata {
            size_bytes: if is_directory { 0 } else { meta.file_size() },
            item_type,
            created_epoch_secs: Self::filetime_to_unix_secs(meta.creation_time()),
            modified_epoch_secs: Self::filetime_to_unix_secs(meta.last_write_time()),
            added_epoch_secs: 0,
            usage_count: 0,
        };

        Ok(Some(ScannedEntry {
            path: path.to_path_buf(),
            file_name,
            extension: raw_ext,
            source,
            kind,
            metadata,
            is_hidden,
            is_system,
            is_directory,
        }))
    }

    fn scan_recursive(
        dir: &Path,
        options: ScanOptions,
        depth: usize,
        out: &mut Vec<ScannedEntry>,
    ) -> Result<(), PlatformError> {
        if depth > MAX_SCAN_DEPTH {
            return Ok(());
        }
        let entries = fs::read_dir(dir).map_err(|e| {
            PlatformError::OperationFailed(format!("read_dir({}): {e}", dir.display()))
        })?;

        for entry_res in entries {
            let Ok(entry) = entry_res else {
                continue;
            };
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let attrs = meta.file_attributes();
            if let Ok(Some(scanned)) = Self::build_entry(&path, &meta, options) {
                let descend = options.recursive
                    && scanned.is_directory
                    && (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) == 0;
                out.push(scanned);
                if descend {
                    let _ = Self::scan_recursive(&path, options, depth + 1, out);
                }
            }
        }
        Ok(())
    }
}

fn headless_known_folder(folder: KnownFolder) -> Option<PathBuf> {
    match folder {
        KnownFolder::UserDesktop => {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Desktop"))
        }
        KnownFolder::Pictures => {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Pictures"))
        }
        KnownFolder::Videos => {
            std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Videos"))
        }
        KnownFolder::PublicDesktop => std::env::var_os("PUBLIC")
            .map(|p| PathBuf::from(p).join("Desktop"))
            .or_else(|| {
                std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("PublicDesktop"))
            }),
    }
}

impl DirectoryScanner for WindowsFilesystem {
    fn desktop_folders(&self) -> Result<DesktopFolders, PlatformError> {
        let user_desktop = self.known_folder(KnownFolder::UserDesktop)?;
        let public_desktop = match self.known_folder(KnownFolder::PublicDesktop) {
            Ok(path) if fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir()) => Some(path),
            _ => None,
        };
        Ok(DesktopFolders {
            user_desktop,
            public_desktop,
        })
    }

    fn known_folder(&self, folder: KnownFolder) -> Result<PathBuf, PlatformError> {
        if std::env::var("DESKR_TEST_HEADLESS_DESKTOP").as_deref() == Ok("1")
            && let Some(test_dir) = headless_known_folder(folder)
        {
            return Ok(test_dir);
        }
        let rfid = match folder {
            KnownFolder::UserDesktop => &FOLDERID_Desktop,
            KnownFolder::PublicDesktop => &FOLDERID_PublicDesktop,
            KnownFolder::Pictures => &FOLDERID_Pictures,
            KnownFolder::Videos => &FOLDERID_Videos,
        };
        let raw_res = {
            // SAFETY: `rfid` points to a static Windows `KNOWNFOLDERID`; `SHGetKnownFolderPath` allocates via COM task allocator.
            unsafe { SHGetKnownFolderPath(rfid, KNOWN_FOLDER_FLAG(0), None) }
        };
        let raw = raw_res.map_err(|e| {
            PlatformError::OperationFailed(format!("SHGetKnownFolderPath({folder:?}): {e}"))
        })?;
        let guard = CoTaskMemGuard(raw);
        // SAFETY: `guard.0` is a valid null-terminated UTF-16 string returned by `SHGetKnownFolderPath`.
        let text = unsafe { guard.0.to_string() }.map_err(|e| {
            PlatformError::OperationFailed(format!("known folder UTF-16 decode: {e}"))
        })?;
        Ok(PathBuf::from(text))
    }

    fn scan_directory(
        &self,
        root: &Path,
        options: ScanOptions,
    ) -> Result<Vec<ScannedEntry>, PlatformError> {
        let meta = fs::symlink_metadata(root).map_err(|e| {
            PlatformError::OperationFailed(format!("stat({}): {e}", root.display()))
        })?;
        if !meta.is_dir() {
            return Err(PlatformError::OperationFailed(format!(
                "scan_directory target is not a directory: {}",
                root.display()
            )));
        }
        let mut out = Vec::new();
        Self::scan_recursive(root, options, 0, &mut out)?;
        out.sort_by(|a, b| {
            normalize_path_key(&a.path.to_string_lossy())
                .cmp(&normalize_path_key(&b.path.to_string_lossy()))
        });
        Ok(out)
    }

    fn inspect_entry(
        &self,
        path: &Path,
        options: ScanOptions,
    ) -> Result<Option<ScannedEntry>, PlatformError> {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(PlatformError::OperationFailed(format!(
                    "symlink_metadata({}): {err}",
                    path.display()
                )));
            }
        };
        Self::build_entry(path, &meta, options)
    }
}
