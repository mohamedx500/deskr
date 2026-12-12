//! Verified on-demand online catalog downloader, SHA-256 verifier, and `%LOCALAPPDATA%` installer.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use deskr_core::sha256::sha256_hex;
use deskr_core::zip_deflate_read::read_zip_entries_under_prefix;
use deskr_core::{
    CatalogDownloadPhase, CatalogDownloadProgress, CoreError, MAX_CURSOR_FILE_BYTES,
    OnlineAssetKind, OnlineCatalogEntry, StoragePaths, inspect_image_file_header,
    inspect_video_file_header, max_bytes_for_online_kind, validate_contained_path,
    validate_cursor_bytes, validate_online_catalog_entry,
};
use deskr_platform::CatalogDownloader;

use crate::FeatureError;

const FUL1E5_ROLE_MAP: &[(&str, &[&str], &str)] = &[
    (
        "arrow",
        &["Pointer.cur", "Default.cur", "normal-select.cur"],
        "arrow.cur",
    ),
    ("help", &["Help.cur", "help-select.cur"], "help.cur"),
    (
        "app_starting",
        &["Work.ani", "working-in-background.ani"],
        "app_starting.ani",
    ),
    ("wait", &["Busy.ani", "busy.ani"], "wait.ani"),
    (
        "crosshair",
        &["Cross.cur", "precision-select.cur"],
        "crosshair.cur",
    ),
    (
        "ibeam",
        &["Text.cur", "IBeam.cur", "text-select.cur"],
        "ibeam.cur",
    ),
    (
        "nw_pen",
        &["Handwriting.cur", "handwriting.cur"],
        "nw_pen.cur",
    ),
    (
        "no",
        &["Unavailable.cur", "Unavailiable.cur", "unavailable.cur"],
        "no.cur",
    ),
    (
        "size_ns",
        &["Vert.cur", "Vertical.cur", "vertical-resize.cur"],
        "size_ns.cur",
    ),
    (
        "size_we",
        &["Horz.cur", "Horizontal.cur", "horizontal-resize.cur"],
        "size_we.cur",
    ),
    (
        "size_nwse",
        &[
            "Dgn1.cur",
            "Dng1.cur",
            "Diagonal_1.cur",
            "diagonal-resize-1.cur",
        ],
        "size_nwse.cur",
    ),
    (
        "size_nesw",
        &[
            "Dgn2.cur",
            "Dng2.cur",
            "Diagonal_2.cur",
            "diagonal-resize-2.cur",
        ],
        "size_nesw.cur",
    ),
    ("size_all", &["Move.cur", "move.cur"], "size_all.cur"),
    (
        "up_arrow",
        &["Alternate.cur", "alt-select.cur"],
        "up_arrow.cur",
    ),
    ("hand", &["Link.cur", "link-select.cur"], "hand.cur"),
    (
        "pin",
        &["Pin.cur", "Link.cur", "link-select.cur"],
        "pin.cur",
    ),
    (
        "person",
        &["Person.cur", "Link.cur", "link-select.cur"],
        "person.cur",
    ),
];

/// Thread-safe progress tracker shared between background download workers and IPC status queries.
#[derive(Debug, Default, Clone)]
pub struct CatalogDownloadTracker {
    inner: Arc<Mutex<BTreeMap<String, CatalogDownloadProgress>>>,
}

impl CatalogDownloadTracker {
    /// Updates or inserts the live progress record for `progress.asset_id`.
    pub fn set(&self, progress: CatalogDownloadProgress) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.insert(progress.asset_id.clone(), progress);
        }
    }

    /// Returns a snapshot of all tracked downloads sorted by asset ID.
    #[must_use]
    pub fn snapshot(&self) -> Vec<CatalogDownloadProgress> {
        self.inner
            .lock()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Returns the live status for a single `asset_id`, if tracked.
    #[must_use]
    pub fn get(&self, asset_id: &str) -> Option<CatalogDownloadProgress> {
        self.inner.lock().ok()?.get(asset_id).cloned()
    }
}

/// Downloads, SHA-256 verifies, header-validates, and atomically installs `entry` into user storage.
pub fn download_and_install_catalog_entry(
    entry: &OnlineCatalogEntry,
    paths: &StoragePaths,
    downloader: &dyn CatalogDownloader,
    tracker: &CatalogDownloadTracker,
) -> Result<PathBuf, FeatureError> {
    validate_online_catalog_entry(entry)?;
    fs::create_dir_all(&paths.user_catalog_staging_dir)
        .map_err(|e| CoreError::Io(format!("create staging dir: {e}")))?;
    let staged = validate_contained_path(
        &paths.user_catalog_staging_dir,
        &format!("{}.part", entry.id),
    )?;
    tracker.set(CatalogDownloadProgress {
        asset_id: entry.id.clone(),
        phase: CatalogDownloadPhase::Downloading,
        bytes_downloaded: 0,
        total_bytes: entry.file_size_bytes,
        installed_path: None,
        error: None,
    });
    let max_bytes = max_bytes_for_online_kind(entry.kind);
    let mut on_progress = |got: u64, total: u64| {
        tracker.set(CatalogDownloadProgress {
            asset_id: entry.id.clone(),
            phase: CatalogDownloadPhase::Downloading,
            bytes_downloaded: got,
            total_bytes: total.max(entry.file_size_bytes),
            installed_path: None,
            error: None,
        });
    };
    if let Err(err) =
        downloader.download_to_file(&entry.download_url, &staged, max_bytes, &mut on_progress)
    {
        let _ = fs::remove_file(&staged);
        record_failed(tracker, entry, &err.to_string());
        return Err(FeatureError::Platform(err));
    }
    verify_and_finalize(entry, &staged, paths, tracker)
}

fn verify_and_finalize(
    entry: &OnlineCatalogEntry,
    staged: &Path,
    paths: &StoragePaths,
    tracker: &CatalogDownloadTracker,
) -> Result<PathBuf, FeatureError> {
    tracker.set(CatalogDownloadProgress {
        asset_id: entry.id.clone(),
        phase: CatalogDownloadPhase::Verifying,
        bytes_downloaded: entry.file_size_bytes,
        total_bytes: entry.file_size_bytes,
        installed_path: None,
        error: None,
    });
    let raw = fs::read(staged).map_err(|e| CoreError::Io(format!("read staged file: {e}")))?;
    if !sha256_hex(&raw).eq_ignore_ascii_case(&entry.sha256) {
        let _ = fs::remove_file(staged);
        let msg = format!("SHA-256 verification failed for '{}'", entry.id);
        record_failed(tracker, entry, &msg);
        return Err(FeatureError::Core(CoreError::Validation {
            field: "catalog.sha256",
            reason: msg,
        }));
    }
    tracker.set(CatalogDownloadProgress {
        asset_id: entry.id.clone(),
        phase: CatalogDownloadPhase::Installing,
        bytes_downloaded: raw.len() as u64,
        total_bytes: raw.len() as u64,
        installed_path: None,
        error: None,
    });
    let installed = match entry.kind {
        OnlineAssetKind::Wallpaper => install_staged_wallpaper(entry, staged, paths),
        OnlineAssetKind::LiveWallpaper => install_staged_live(entry, staged, paths),
        OnlineAssetKind::CursorPack => install_staged_cursor_zip(entry, &raw, staged, paths),
    };
    match installed {
        Ok(final_path) => {
            tracker.set(CatalogDownloadProgress {
                asset_id: entry.id.clone(),
                phase: CatalogDownloadPhase::Completed,
                bytes_downloaded: raw.len() as u64,
                total_bytes: raw.len() as u64,
                installed_path: Some(final_path.to_string_lossy().into_owned()),
                error: None,
            });
            Ok(final_path)
        }
        Err(err) => {
            let _ = fs::remove_file(staged);
            record_failed(tracker, entry, &err.to_string());
            Err(err)
        }
    }
}

fn install_staged_wallpaper(
    entry: &OnlineCatalogEntry,
    staged: &Path,
    paths: &StoragePaths,
) -> Result<PathBuf, FeatureError> {
    let _ = inspect_image_file_header(staged)?;
    fs::create_dir_all(&paths.user_wallpapers_dir)
        .map_err(|e| CoreError::Io(format!("mkdir user_wallpapers_dir: {e}")))?;
    let dest = validate_contained_path(&paths.user_wallpapers_dir, &entry.file_name)?;
    let _ = fs::remove_file(&dest);
    fs::rename(staged, &dest).map_err(|e| CoreError::Io(format!("install wallpaper: {e}")))?;
    Ok(dest)
}

fn install_staged_live(
    entry: &OnlineCatalogEntry,
    staged: &Path,
    paths: &StoragePaths,
) -> Result<PathBuf, FeatureError> {
    let _ = inspect_video_file_header(staged)?;
    fs::create_dir_all(&paths.user_live_wallpapers_dir)
        .map_err(|e| CoreError::Io(format!("mkdir user_live_wallpapers_dir: {e}")))?;
    let dest = validate_contained_path(&paths.user_live_wallpapers_dir, &entry.file_name)?;
    let _ = fs::remove_file(&dest);
    fs::rename(staged, &dest).map_err(|e| CoreError::Io(format!("install live wallpaper: {e}")))?;
    Ok(dest)
}

fn install_staged_cursor_zip(
    entry: &OnlineCatalogEntry,
    zip_bytes: &[u8],
    staged: &Path,
    paths: &StoragePaths,
) -> Result<PathBuf, FeatureError> {
    let prefix = entry.cursor_zip_prefix.as_deref().unwrap_or("");
    let files = read_zip_entries_under_prefix(zip_bytes, prefix, 32 * 1024 * 1024)?;
    fs::create_dir_all(&paths.user_cursors_dir)
        .map_err(|e| CoreError::Io(format!("mkdir user_cursors_dir: {e}")))?;
    let pack_dir = validate_contained_path(&paths.user_cursors_dir, &entry.id)?;
    let _ = fs::remove_dir_all(&pack_dir);
    fs::create_dir_all(&pack_dir).map_err(|e| CoreError::Io(format!("mkdir cursor pack: {e}")))?;
    let mut roles = BTreeMap::new();
    for &(role, candidates, dst_name) in FUL1E5_ROLE_MAP {
        let Some(data) = candidates.iter().find_map(|c| files.get(*c)) else {
            return Err(FeatureError::Core(CoreError::Validation {
                field: "catalog.cursor",
                reason: format!("cursor zip missing required role '{role}'"),
            }));
        };
        if data.len() > MAX_CURSOR_FILE_BYTES {
            return Err(FeatureError::Core(CoreError::Validation {
                field: "catalog.cursor",
                reason: "cursor binary exceeds 4 MiB ceiling".into(),
            }));
        }
        validate_cursor_bytes(data)?;
        let out_file = validate_contained_path(&pack_dir, dst_name)?;
        fs::write(&out_file, data).map_err(|e| CoreError::Io(format!("write cursor file: {e}")))?;
        roles.insert(role, dst_name);
    }
    write_installed_pack_toml(&pack_dir, entry, &roles)?;
    let _ = fs::remove_file(staged);
    Ok(pack_dir)
}

fn write_installed_pack_toml(
    pack_dir: &Path,
    entry: &OnlineCatalogEntry,
    roles: &BTreeMap<&str, &str>,
) -> Result<(), FeatureError> {
    let mut lines = vec![
        "schema_version = 1".to_owned(),
        format!("id = \"{}\"", entry.id),
        format!("name = \"{}\"", entry.title),
        format!("author = \"{}\"", entry.author),
        format!("license = \"{}\"", entry.license),
        String::new(),
        "[roles]".to_owned(),
    ];
    for (role, file) in roles {
        lines.push(format!("{role} = \"{file}\""));
    }
    fs::write(pack_dir.join("pack.toml"), lines.join("\n") + "\n")
        .map_err(|e| CoreError::Io(format!("write pack.toml: {e}")))?;
    Ok(())
}

fn record_failed(tracker: &CatalogDownloadTracker, entry: &OnlineCatalogEntry, msg: &str) {
    tracker.set(CatalogDownloadProgress {
        asset_id: entry.id.clone(),
        phase: CatalogDownloadPhase::Failed,
        bytes_downloaded: 0,
        total_bytes: entry.file_size_bytes,
        installed_path: None,
        error: Some(msg.to_owned()),
    });
}

#[cfg(test)]
#[path = "online_catalog_manager_tests.rs"]
mod tests;
