//! Verified discovery for bundled & user Live Wallpapers and the On-Demand Online Catalog.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use deskr_core::sha256::sha256_hex;
use deskr_core::{
    AssetManifest, LiveWallpaperManifestEntry, OnlineCatalogEntry,
    STARTER_LIVE_WALLPAPER_MANIFEST_SHA256, STARTER_ONLINE_CATALOG_SHA256, inspect_image_header,
    inspect_video_file_header, is_supported_live_video_extension, resolve_bundled_assets_dir,
    validate_contained_path, validate_live_wallpaper_entry, validate_online_catalog_entry,
    verify_pinned_manifest_bytes,
};

use crate::asset_library_verify::humanize_slug;

/// Verified local or downloaded live wallpaper video asset with poster & thumbnail metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWallpaperLibraryItem {
    /// Stable asset slug (e.g. `"lujiazui_neon_night"`).
    pub id: String,
    /// Human-readable display title.
    pub title: String,
    /// Absolute path to the `.mp4`/`.webm` video file on disk.
    pub video_path: PathBuf,
    /// Optional path to the full-resolution static WebP poster.
    pub poster_path: Option<PathBuf>,
    /// Optional path to the `480x270` WebP preview thumbnail.
    pub thumb_path: Option<PathBuf>,
    /// Creator / agency attribution.
    pub author: String,
    /// Verified upstream provenance URL.
    pub source_url: String,
    /// SPDX license identifier or `Local`.
    pub license: String,
    /// Canonical license URL.
    pub license_url: String,
    /// Attribution notice.
    pub attribution: String,
    /// Verified lowercase hex SHA-256 digest of `video_path`.
    pub sha256: String,
    /// Encoded video width in pixels.
    pub width: u32,
    /// Encoded video height in pixels.
    pub height: u32,
    /// Encoded FPS.
    pub fps: u16,
    /// Clip loop duration in milliseconds.
    pub duration_ms: u32,
    /// File size in bytes.
    pub file_size_bytes: u64,
    /// Visual category slug.
    pub category: String,
    /// Visual tone tag.
    pub tone: String,
    /// `true` when loaded from writable `%LOCALAPPDATA%\deskr\assets\live_wallpapers\`.
    pub is_user_asset: bool,
}

/// Verified entry in the bundled on-demand online catalog (`assets/catalog/online_catalog.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineCatalogLibraryItem {
    /// Validated online catalog entry metadata, download URL, and expected SHA-256.
    pub entry: OnlineCatalogEntry,
    /// Optional bundled local preview image path under `assets/catalog/previews/`.
    pub local_preview_path: Option<PathBuf>,
}

/// Discovers verified read-only starter live wallpapers in `<exe_dir>/assets/live_wallpapers/`.
#[must_use]
pub fn discover_live_wallpaper_library() -> Vec<LiveWallpaperLibraryItem> {
    static CACHED: OnceLock<Vec<LiveWallpaperLibraryItem>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let Some(assets) = resolve_bundled_assets_dir() else {
                return Vec::new();
            };
            load_manifest_live_wallpapers(
                &assets.join("live_wallpapers"),
                Some(STARTER_LIVE_WALLPAPER_MANIFEST_SHA256),
                false,
            )
        })
        .clone()
}

/// Merges verified starter live wallpapers with validated user live wallpapers.
#[must_use]
pub fn discover_live_wallpaper_library_merged(
    user_live_dir: Option<&Path>,
) -> Vec<LiveWallpaperLibraryItem> {
    let mut out = discover_live_wallpaper_library();
    let mut seen: BTreeSet<String> = out.iter().map(|i| i.id.clone()).collect();
    if let Some(dir) = user_live_dir
        && dir.is_dir()
    {
        for item in scan_user_live_wallpapers(dir) {
            if seen.insert(item.id.clone()) {
                out.push(item);
            }
        }
    }
    out
}

/// Loads and verifies live wallpapers from `dir/manifest.json` against an optional pin.
#[must_use]
pub fn load_manifest_live_wallpapers(
    dir: &Path,
    expected_pin: Option<&str>,
    is_user_asset: bool,
) -> Vec<LiveWallpaperLibraryItem> {
    let Ok(raw) = fs::read(dir.join("manifest.json")) else {
        return Vec::new();
    };
    if let Some(pin) = expected_pin
        && let Err(e) = verify_pinned_manifest_bytes(&raw, pin)
    {
        tracing::warn!(dir = %dir.display(), error = %e, "rejected tampered live wallpaper manifest");
        return Vec::new();
    }
    let Ok(manifest) =
        AssetManifest::<LiveWallpaperManifestEntry>::parse_json_bytes(&raw, "live_wallpapers")
    else {
        return Vec::new();
    };
    manifest
        .entries
        .iter()
        .filter_map(|e| verify_live_entry(dir, e, is_user_asset))
        .collect()
}

fn verify_live_entry(
    dir: &Path,
    entry: &LiveWallpaperManifestEntry,
    is_user_asset: bool,
) -> Option<LiveWallpaperLibraryItem> {
    validate_live_wallpaper_entry(entry).ok()?;
    let video_path = validate_contained_path(dir, &entry.video_file).ok()?;
    let poster_path = validate_contained_path(dir, &entry.poster).ok()?;
    let thumb_path = validate_contained_path(dir, &entry.thumb).ok()?;
    let _ = inspect_video_file_header(&video_path).ok()?;
    let video_bytes = fs::read(&video_path).ok()?;
    let poster_bytes = fs::read(&poster_path).ok()?;
    let thumb_bytes = fs::read(&thumb_path).ok()?;
    if !sha256_hex(&video_bytes).eq_ignore_ascii_case(&entry.sha256)
        || !sha256_hex(&poster_bytes).eq_ignore_ascii_case(&entry.poster_sha256)
        || !sha256_hex(&thumb_bytes).eq_ignore_ascii_case(&entry.thumb_sha256)
    {
        tracing::warn!(id = %entry.id, "skipping live wallpaper with SHA-256 mismatch");
        return None;
    }
    let _ = inspect_image_header(&poster_bytes).ok()?;
    let _ = inspect_image_header(&thumb_bytes).ok()?;
    Some(LiveWallpaperLibraryItem {
        id: entry.id.clone(),
        title: entry.title.clone(),
        video_path,
        poster_path: Some(poster_path),
        thumb_path: Some(thumb_path),
        author: entry.author.clone(),
        source_url: entry.source_url.clone(),
        license: entry.license.clone(),
        license_url: entry.license_url.clone(),
        attribution: entry.attribution.clone(),
        sha256: entry.sha256.clone(),
        width: entry.width,
        height: entry.height,
        fps: entry.fps,
        duration_ms: entry.duration_ms,
        file_size_bytes: entry.file_size_bytes,
        category: entry.category.clone(),
        tone: entry.tone.clone(),
        is_user_asset,
    })
}

fn scan_user_live_wallpapers(dir: &Path) -> Vec<LiveWallpaperLibraryItem> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_supported_live_video_extension(&p.to_string_lossy()))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|p| build_user_live_item(dir, &p))
        .collect()
}

fn build_user_live_item(dir: &Path, path: &Path) -> Option<LiveWallpaperLibraryItem> {
    let fname = path.file_name()?.to_str()?;
    let safe_path = validate_contained_path(dir, fname).ok()?;
    let _ = inspect_video_file_header(&safe_path).ok()?;
    let size = fs::metadata(&safe_path).ok()?.len();
    let stem = safe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("live_wallpaper")
        .to_owned();
    Some(LiveWallpaperLibraryItem {
        title: humanize_slug(&stem),
        id: stem,
        video_path: safe_path,
        poster_path: None,
        thumb_path: None,
        author: "Downloaded / Local".to_owned(),
        source_url: String::new(),
        license: "Verified".to_owned(),
        license_url: String::new(),
        attribution: String::new(),
        sha256: String::new(),
        width: 1920,
        height: 1080,
        fps: 30,
        duration_ms: 0,
        file_size_bytes: size,
        category: "live_wallpapers".to_owned(),
        tone: "dark".to_owned(),
        is_user_asset: true,
    })
}

/// Discovers and verifies the pinned on-demand online catalog (`assets/catalog/online_catalog.json`).
#[must_use]
pub fn discover_online_catalog() -> Vec<OnlineCatalogLibraryItem> {
    static CACHED: OnceLock<Vec<OnlineCatalogLibraryItem>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let Some(assets) = resolve_bundled_assets_dir() else {
                return Vec::new();
            };
            load_online_catalog_from_dir(
                &assets.join("catalog"),
                Some(STARTER_ONLINE_CATALOG_SHA256),
            )
        })
        .clone()
}

/// Loads and validates `online_catalog.json` from `cat_dir` with an optional compiled-in SHA-256 pin.
#[must_use]
pub fn load_online_catalog_from_dir(
    cat_dir: &Path,
    expected_pin: Option<&str>,
) -> Vec<OnlineCatalogLibraryItem> {
    let Ok(raw) = fs::read(cat_dir.join("online_catalog.json")) else {
        return Vec::new();
    };
    if let Some(pin) = expected_pin
        && let Err(e) = verify_pinned_manifest_bytes(&raw, pin)
    {
        tracing::warn!(dir = %cat_dir.display(), error = %e, "rejected tampered online_catalog.json");
        return Vec::new();
    }
    let Ok(manifest) =
        AssetManifest::<OnlineCatalogEntry>::parse_json_bytes(&raw, "online_catalog")
    else {
        return Vec::new();
    };
    manifest
        .entries
        .into_iter()
        .filter_map(|entry| {
            validate_online_catalog_entry(&entry).ok()?;
            let local_preview_path = entry
                .local_preview
                .as_deref()
                .and_then(|rel| validate_contained_path(cat_dir, rel).ok())
                .filter(|p| p.is_file());
            Some(OnlineCatalogLibraryItem {
                entry,
                local_preview_path,
            })
        })
        .collect()
}
