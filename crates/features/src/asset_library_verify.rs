//! Verified manifest loading, SHA-256 checking, and corrupt-asset skipping for external `assets/`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use deskr_core::sha256::sha256_hex;
use deskr_core::{
    AssetManifest, CursorPackManifest, CursorPackManifestEntry, DeskrThemeBundle,
    MAX_CURSOR_FILE_BYTES, ThemeManifestEntry, WallpaperManifestEntry, inspect_image_file_header,
    inspect_image_header, is_supported_wallpaper_extension, validate_contained_path,
    validate_cursor_bytes, validate_cursor_entry, validate_theme_entry, validate_wallpaper_entry,
    verify_pinned_manifest_bytes,
};

use crate::asset_library::{CursorPackLibraryItem, ThemeLibraryItem, WallpaperLibraryItem};

/// Computes the canonical SHA-256 digest of a cursor pack (`LICENSE`, `pack.toml`, and mapped cursors).
#[must_use]
pub fn compute_cursor_pack_digest(
    pack_dir: &Path,
    manifest: &CursorPackManifest,
) -> Option<String> {
    let mut rel_files: BTreeSet<String> = BTreeSet::new();
    rel_files.insert("pack.toml".to_owned());
    if pack_dir.join("LICENSE").is_file() {
        rel_files.insert("LICENSE".to_owned());
    }
    for rel in manifest.roles.values() {
        rel_files.insert(rel.clone());
    }
    let mut payload = Vec::new();
    for rel in rel_files {
        let target = validate_contained_path(pack_dir, &rel).ok()?;
        let bytes = fs::read(&target).ok()?;
        payload.extend_from_slice(rel.as_bytes());
        payload.push(b'\n');
        payload.extend_from_slice(bytes.len().to_string().as_bytes());
        payload.push(b'\n');
        payload.extend_from_slice(&bytes);
        payload.push(b'\n');
    }
    Some(sha256_hex(&payload))
}

/// Loads and verifies wallpapers from `wp_dir/manifest.json` against an optional compiled-in pin.
#[must_use]
pub fn load_manifest_wallpapers(
    wp_dir: &Path,
    expected_manifest_pin: Option<&str>,
    is_user_asset: bool,
) -> Vec<WallpaperLibraryItem> {
    let Ok(raw) = fs::read(wp_dir.join("manifest.json")) else {
        return Vec::new();
    };
    if let Some(pin) = expected_manifest_pin
        && let Err(e) = verify_pinned_manifest_bytes(&raw, pin)
    {
        tracing::warn!(dir = %wp_dir.display(), error = %e, "rejected tampered wallpaper manifest");
        return Vec::new();
    }
    let Ok(manifest) =
        AssetManifest::<WallpaperManifestEntry>::parse_json_bytes(&raw, "wallpapers")
    else {
        tracing::warn!(dir = %wp_dir.display(), "invalid wallpaper manifest.json");
        return Vec::new();
    };
    let mut verified_paths: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut items = Vec::new();
    for entry in &manifest.entries {
        if let Some(item) = verify_wallpaper_entry(wp_dir, entry, is_user_asset) {
            verified_paths.insert(item.id.clone(), item.path.clone());
            items.push((entry.pair_id.clone(), item));
        }
    }
    items
        .into_iter()
        .map(|(pair_id, mut item)| {
            item.night_pair_path = pair_id.and_then(|pid| verified_paths.get(&pid).cloned());
            item
        })
        .collect()
}

fn verify_wallpaper_entry(
    wp_dir: &Path,
    entry: &WallpaperManifestEntry,
    is_user_asset: bool,
) -> Option<WallpaperLibraryItem> {
    validate_wallpaper_entry(entry).ok()?;
    let img_path = validate_contained_path(wp_dir, &entry.file).ok()?;
    let thumb_path = validate_contained_path(wp_dir, &entry.thumb).ok()?;
    let img_bytes = fs::read(&img_path).ok()?;
    let thumb_bytes = fs::read(&thumb_path).ok()?;
    if !sha256_hex(&img_bytes).eq_ignore_ascii_case(&entry.sha256)
        || !sha256_hex(&thumb_bytes).eq_ignore_ascii_case(&entry.thumb_sha256)
    {
        tracing::warn!(id = %entry.id, "skipping wallpaper with SHA-256 mismatch");
        return None;
    }
    let info = inspect_image_header(&img_bytes).ok()?;
    let _ = inspect_image_header(&thumb_bytes).ok()?;
    Some(WallpaperLibraryItem {
        id: entry.id.clone(),
        title: entry.title.clone(),
        path: img_path,
        thumb_path: Some(thumb_path),
        author: entry.author.clone(),
        source_url: entry.source_url.clone(),
        license: entry.license.clone(),
        license_url: entry.license_url.clone(),
        attribution: entry.attribution.clone(),
        sha256: entry.sha256.clone(),
        width: info.width,
        height: info.height,
        tone: entry.tone.clone(),
        category: if entry.category.is_empty() {
            "landscapes".to_owned()
        } else {
            entry.category.clone()
        },
        quality_tier: if entry.quality_tier.is_empty() {
            tier_for_dims(info.width, info.height).to_owned()
        } else {
            entry.quality_tier.clone()
        },
        night_pair_path: None,
        is_user_asset,
    })
}

/// Scans writable user wallpaper files in `wp_dir`, skipping corrupt, symlink, or oversized images.
#[must_use]
pub fn scan_unmanifested_wallpapers(
    wp_dir: &Path,
    is_user_asset: bool,
) -> Vec<WallpaperLibraryItem> {
    let Ok(entries) = fs::read_dir(wp_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_supported_wallpaper_extension(&p.to_string_lossy()))
        .collect();
    files.sort();
    files
        .into_iter()
        .filter_map(|path| build_unmanifested_wallpaper(wp_dir, &path, is_user_asset))
        .collect()
}

fn build_unmanifested_wallpaper(
    wp_dir: &Path,
    path: &Path,
    is_user_asset: bool,
) -> Option<WallpaperLibraryItem> {
    let fname = path.file_name()?.to_str()?;
    let safe_path = validate_contained_path(wp_dir, fname).ok()?;
    let info = match inspect_image_file_header(&safe_path) {
        Ok(i) => i,
        Err(e) => {
            tracing::warn!(path = %safe_path.display(), error = %e, "skipping invalid user wallpaper");
            return None;
        }
    };
    let stem = safe_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("wallpaper")
        .to_owned();
    Some(WallpaperLibraryItem {
        title: humanize_slug(&stem),
        id: stem,
        path: safe_path,
        thumb_path: None,
        author: "Local User".to_owned(),
        source_url: String::new(),
        license: "Local".to_owned(),
        license_url: String::new(),
        attribution: String::new(),
        sha256: String::new(),
        width: info.width,
        height: info.height,
        tone: "neutral".to_owned(),
        category: "custom".to_owned(),
        quality_tier: tier_for_dims(info.width, info.height).to_owned(),
        night_pair_path: None,
        is_user_asset,
    })
}

/// Loads and verifies bundled cursor packs from `cursors_root/manifest.json` against a compiled-in pin.
#[must_use]
pub fn load_manifest_cursor_packs(
    cursors_root: &Path,
    expected_manifest_pin: Option<&str>,
    is_user_asset: bool,
) -> Vec<CursorPackLibraryItem> {
    let Ok(raw) = fs::read(cursors_root.join("manifest.json")) else {
        return Vec::new();
    };
    if let Some(pin) = expected_manifest_pin
        && let Err(e) = verify_pinned_manifest_bytes(&raw, pin)
    {
        tracing::warn!(dir = %cursors_root.display(), error = %e, "rejected tampered cursor manifest");
        return Vec::new();
    }
    let Ok(manifest) = AssetManifest::<CursorPackManifestEntry>::parse_json_bytes(&raw, "cursors")
    else {
        tracing::warn!(dir = %cursors_root.display(), "invalid cursor manifest.json");
        return Vec::new();
    };
    manifest
        .entries
        .iter()
        .filter_map(|e| verify_cursor_pack_entry(cursors_root, e, is_user_asset))
        .collect()
}

fn verify_cursor_pack_entry(
    cursors_root: &Path,
    entry: &CursorPackManifestEntry,
    is_user_asset: bool,
) -> Option<CursorPackLibraryItem> {
    validate_cursor_entry(entry).ok()?;
    let pack_dir = validate_contained_path(cursors_root, &entry.dir).ok()?;
    let preview_path = validate_contained_path(cursors_root, &entry.preview).ok()?;
    let preview_bytes = fs::read(&preview_path).ok()?;
    if !sha256_hex(&preview_bytes).eq_ignore_ascii_case(&entry.preview_sha256) {
        tracing::warn!(id = %entry.id, "skipping cursor pack with preview SHA-256 mismatch");
        return None;
    }
    let _ = inspect_image_header(&preview_bytes).ok()?;
    let raw_toml = fs::read_to_string(pack_dir.join("pack.toml")).ok()?;
    let pack_manifest = CursorPackManifest::parse_and_validate(&raw_toml).ok()?;
    if pack_manifest.id != entry.id {
        return None;
    }
    let digest = compute_and_validate_cursor_pack(&pack_dir, &pack_manifest)?;
    if !digest.eq_ignore_ascii_case(&entry.sha256) {
        tracing::warn!(id = %entry.id, "skipping cursor pack with digest mismatch");
        return None;
    }
    Some(CursorPackLibraryItem {
        manifest: pack_manifest,
        pack_dir,
        preview_path: Some(preview_path),
        source_url: entry.source_url.clone(),
        license_url: entry.license_url.clone(),
        attribution: entry.attribution.clone(),
        sha256: entry.sha256.clone(),
        is_user_asset,
    })
}

fn compute_and_validate_cursor_pack(
    pack_dir: &Path,
    manifest: &CursorPackManifest,
) -> Option<String> {
    let mut rel_files: BTreeSet<String> = BTreeSet::new();
    rel_files.insert("pack.toml".to_owned());
    if pack_dir.join("LICENSE").is_file() {
        rel_files.insert("LICENSE".to_owned());
    }
    let role_set: BTreeSet<&str> = manifest.roles.values().map(String::as_str).collect();
    for rel in &role_set {
        rel_files.insert((*rel).to_owned());
    }
    let mut payload = Vec::new();
    for rel in rel_files {
        let target = validate_contained_path(pack_dir, &rel).ok()?;
        let bytes = fs::read(&target).ok()?;
        if role_set.contains(rel.as_str())
            && (bytes.len() > MAX_CURSOR_FILE_BYTES || validate_cursor_bytes(&bytes).is_err())
        {
            tracing::warn!(id = %manifest.id, file = %rel, "skipping cursor pack with invalid binary");
            return None;
        }
        payload.extend_from_slice(rel.as_bytes());
        payload.push(b'\n');
        payload.extend_from_slice(bytes.len().to_string().as_bytes());
        payload.push(b'\n');
        payload.extend_from_slice(&bytes);
        payload.push(b'\n');
    }
    Some(sha256_hex(&payload))
}

/// Loads and verifies bundled `.deskrtheme` files from `themes_root/manifest.json` against a pin.
#[must_use]
pub fn load_manifest_themes(
    themes_root: &Path,
    expected_manifest_pin: Option<&str>,
    is_user_asset: bool,
) -> Vec<ThemeLibraryItem> {
    let Ok(raw) = fs::read(themes_root.join("manifest.json")) else {
        return Vec::new();
    };
    if let Some(pin) = expected_manifest_pin
        && let Err(e) = verify_pinned_manifest_bytes(&raw, pin)
    {
        tracing::warn!(dir = %themes_root.display(), error = %e, "rejected tampered theme manifest");
        return Vec::new();
    }
    let Ok(manifest) = AssetManifest::<ThemeManifestEntry>::parse_json_bytes(&raw, "themes") else {
        tracing::warn!(dir = %themes_root.display(), "invalid theme manifest.json");
        return Vec::new();
    };
    manifest
        .entries
        .iter()
        .filter_map(|e| verify_theme_entry(themes_root, e, is_user_asset))
        .collect()
}

fn verify_theme_entry(
    themes_root: &Path,
    entry: &ThemeManifestEntry,
    is_user_asset: bool,
) -> Option<ThemeLibraryItem> {
    validate_theme_entry(entry).ok()?;
    let bundle_path = validate_contained_path(themes_root, &entry.file).ok()?;
    let thumb_path = validate_contained_path(themes_root, &entry.thumb).ok()?;
    let bundle_bytes = fs::read(&bundle_path).ok()?;
    let thumb_bytes = fs::read(&thumb_path).ok()?;
    if !sha256_hex(&bundle_bytes).eq_ignore_ascii_case(&entry.sha256)
        || !sha256_hex(&thumb_bytes).eq_ignore_ascii_case(&entry.thumb_sha256)
    {
        tracing::warn!(id = %entry.id, "skipping theme bundle with SHA-256 mismatch");
        return None;
    }
    let _ = inspect_image_header(&thumb_bytes).ok()?;
    let bundle = DeskrThemeBundle::from_zip_bytes(&bundle_bytes).ok()?;
    if bundle.manifest.id != entry.id {
        return None;
    }
    Some(ThemeLibraryItem {
        manifest: bundle.manifest,
        bundle_path,
        thumb_path: Some(thumb_path),
        source_url: entry.source_url.clone(),
        license_url: entry.license_url.clone(),
        attribution: entry.attribution.clone(),
        sha256: entry.sha256.clone(),
        wallpaper_id: entry.wallpaper_id.clone(),
        is_user_asset,
    })
}

pub(crate) fn tier_for_dims(width: u32, height: u32) -> &'static str {
    if width >= 3840 || height >= 2160 {
        "4K"
    } else if width >= 2560 || height >= 1440 {
        "1440p"
    } else {
        "1080p"
    }
}

pub(crate) fn humanize_slug(slug: &str) -> String {
    slug.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
