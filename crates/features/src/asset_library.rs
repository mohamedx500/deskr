//! Discovery and verified provenance for external read-only (`assets/`) and writable user assets.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use deskr_core::{
    BUILTIN_VECTOR_PACK_ID, CursorPackManifest, STARTER_CURSOR_MANIFEST_SHA256,
    STARTER_THEME_MANIFEST_SHA256, STARTER_WALLPAPER_MANIFEST_SHA256, ThemeManifest,
    resolve_bundled_assets_dir, validate_contained_path, validate_safe_asset_id,
    validate_safe_relative_path,
};

use crate::asset_library_verify::{
    load_manifest_cursor_packs, load_manifest_themes, load_manifest_wallpapers,
    scan_unmanifested_wallpapers,
};

/// Metadata and provenance for a curated or user-imported wallpaper asset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperLibraryItem {
    /// Stable filename stem / manifest ID (e.g. `"abyfjorden_milky_way"`).
    pub id: String,
    /// Human-readable title (e.g. `"Åbyfjorden Milky Way"`).
    pub title: String,
    /// Absolute path to the full-resolution wallpaper image on disk.
    pub path: PathBuf,
    /// Optional path to the pre-generated WebP thumbnail (`480x270`).
    pub thumb_path: Option<PathBuf>,
    /// Creator / photographer attribution.
    pub author: String,
    /// Verified upstream source URL (empty for local user imports).
    pub source_url: String,
    /// Verified SPDX license (e.g. `"CC0-1.0"`, `"Local"`).
    pub license: String,
    /// Canonical license URL (empty for local user imports).
    pub license_url: String,
    /// Optional attribution statement.
    pub attribution: String,
    /// Lowercase hex SHA-256 digest when verified from a manifest.
    pub sha256: String,
    /// Verified image width in pixels.
    pub width: u32,
    /// Verified image height in pixels.
    pub height: u32,
    /// Tone category (`"dark"`, `"dusk"`, `"light"`, `"neutral"`, `"warm"`).
    pub tone: String,
    /// Visual category slug (`"nature"`, `"city_night"`, `"space_aurora"`, etc.).
    pub category: String,
    /// Resolution tier badge (`"4K"`, `"1440p"`, `"1080p"`).
    pub quality_tier: String,
    /// Optional matched Day/Night counterpart path for one-click pairing.
    pub night_pair_path: Option<PathBuf>,
    /// `true` if stored under writable `%LOCALAPPDATA%\deskr\assets\wallpapers\`.
    pub is_user_asset: bool,
}

/// Verified external cursor pack with full provenance and preview strip path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorPackLibraryItem {
    /// Validated `pack.toml` manifest.
    pub manifest: CursorPackManifest,
    /// Absolute pack directory on disk.
    pub pack_dir: PathBuf,
    /// Optional crisp multi-role preview strip (`preview.webp`).
    pub preview_path: Option<PathBuf>,
    /// Upstream repository / release URL.
    pub source_url: String,
    /// Canonical SPDX license URL.
    pub license_url: String,
    /// Attribution notice.
    pub attribution: String,
    /// Verified pack digest SHA-256.
    pub sha256: String,
    /// `true` if loaded from writable user storage.
    pub is_user_asset: bool,
}

/// Verified `.deskrtheme` bundle entry with full provenance and thumbnail path.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeLibraryItem {
    /// Validated `manifest.toml` extracted from the `.deskrtheme` archive.
    pub manifest: ThemeManifest,
    /// Absolute path to the `.deskrtheme` bundle file.
    pub bundle_path: PathBuf,
    /// Optional path to the crisp WebP thumbnail preview.
    pub thumb_path: Option<PathBuf>,
    /// Upstream provenance URL.
    pub source_url: String,
    /// Canonical SPDX license URL.
    pub license_url: String,
    /// Attribution notice.
    pub attribution: String,
    /// Verified `.deskrtheme` SHA-256 digest.
    pub sha256: String,
    /// Paired wallpaper asset ID.
    pub wallpaper_id: String,
    /// `true` if loaded from writable user storage.
    pub is_user_asset: bool,
}

/// Discovers verified read-only bundled `CC0-1.0` wallpapers in `<exe_dir>/assets/wallpapers/`.
#[must_use]
pub fn discover_wallpaper_library() -> Vec<WallpaperLibraryItem> {
    static CACHED: OnceLock<Vec<WallpaperLibraryItem>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let Some(assets) = resolve_bundled_assets_dir() else {
                return Vec::new();
            };
            load_manifest_wallpapers(
                &assets.join("wallpapers"),
                Some(STARTER_WALLPAPER_MANIFEST_SHA256),
                false,
            )
        })
        .clone()
}

/// Merges verified read-only bundled wallpapers with validated writable user wallpapers.
#[must_use]
pub fn discover_wallpaper_library_merged(
    user_wallpapers_dir: Option<&Path>,
) -> Vec<WallpaperLibraryItem> {
    let mut out = discover_wallpaper_library();
    let mut seen: BTreeSet<String> = out.iter().map(|w| w.id.clone()).collect();
    if let Some(dir) = user_wallpapers_dir
        && dir.is_dir()
    {
        for item in discover_wallpaper_library_in(dir) {
            if seen.insert(item.id.clone()) {
                out.push(item);
            }
        }
    }
    out
}

/// Discovers wallpapers in an explicit directory (uses `manifest.json` if present, else scans safe images).
#[must_use]
pub fn discover_wallpaper_library_in(wp_dir: &Path) -> Vec<WallpaperLibraryItem> {
    if wp_dir.join("manifest.json").is_file() {
        return load_manifest_wallpapers(wp_dir, None, true);
    }
    scan_unmanifested_wallpapers(wp_dir, true)
}

/// Resolves a cursor pack directory from writable user roots first, then read-only `assets/cursors/`.
#[must_use]
pub fn resolve_cursor_pack_dir(pack_id: &str, cursors_dir: &Path) -> Option<PathBuf> {
    validate_safe_asset_id(pack_id).ok()?;
    for root in user_cursor_roots(cursors_dir) {
        if let Ok(cand) = validate_contained_path(&root, pack_id)
            && cand.join("pack.toml").is_file()
        {
            return Some(cand);
        }
    }
    if let Some(assets) = resolve_bundled_assets_dir() {
        let bundled_root = assets.join("cursors");
        if let Ok(cand) = validate_contained_path(&bundled_root, pack_id)
            && cand.join("pack.toml").is_file()
        {
            return Some(cand);
        }
    }
    None
}

/// Discovers all real external cursor pack manifests (user imports + verified bundled starter packs).
///
/// Procedural `deskr_vector` is intentionally excluded from the user-facing gallery.
#[must_use]
pub fn discover_cursor_pack_manifests(cursors_dir: &Path) -> Vec<CursorPackManifest> {
    discover_cursor_pack_library(cursors_dir)
        .into_iter()
        .map(|item| item.manifest)
        .collect()
}

/// Discovers all real external cursor packs with full provenance and preview strip paths.
#[must_use]
pub fn discover_cursor_pack_library(cursors_dir: &Path) -> Vec<CursorPackLibraryItem> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for root in user_cursor_roots(cursors_dir) {
        for item in read_user_cursor_packs(&root) {
            if item.manifest.id != BUILTIN_VECTOR_PACK_ID && seen.insert(item.manifest.id.clone()) {
                out.push(item);
            }
        }
    }
    for item in bundled_cursor_pack_library() {
        if item.manifest.id != BUILTIN_VECTOR_PACK_ID && seen.insert(item.manifest.id.clone()) {
            out.push(item);
        }
    }
    out
}

fn bundled_cursor_pack_library() -> Vec<CursorPackLibraryItem> {
    static BUNDLED: OnceLock<Vec<CursorPackLibraryItem>> = OnceLock::new();
    BUNDLED
        .get_or_init(|| {
            resolve_bundled_assets_dir()
                .map(|a| {
                    load_manifest_cursor_packs(
                        &a.join("cursors"),
                        Some(STARTER_CURSOR_MANIFEST_SHA256),
                        false,
                    )
                })
                .unwrap_or_default()
        })
        .clone()
}

fn read_user_cursor_packs(root: &Path) -> Vec<CursorPackLibraryItem> {
    if !root.is_dir() {
        return Vec::new();
    }
    if root.join("manifest.json").is_file() {
        return load_manifest_cursor_packs(root, None, true);
    }
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut packs: Vec<CursorPackLibraryItem> = entries
        .filter_map(Result::ok)
        .filter_map(|e| read_single_user_cursor_pack(root, &e.path()))
        .collect();
    packs.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    packs
}

fn read_single_user_cursor_pack(root: &Path, dir: &Path) -> Option<CursorPackLibraryItem> {
    let name = dir.file_name()?.to_str()?;
    let safe_dir = validate_contained_path(root, name).ok()?;
    if !safe_dir.is_dir() {
        return None;
    }
    let raw = fs::read_to_string(safe_dir.join("pack.toml")).ok()?;
    let manifest = CursorPackManifest::parse_and_validate(&raw).ok()?;
    let preview_path = safe_dir
        .join("preview.webp")
        .is_file()
        .then(|| safe_dir.join("preview.webp"));
    Some(CursorPackLibraryItem {
        manifest,
        pack_dir: safe_dir,
        preview_path,
        source_url: String::new(),
        license_url: String::new(),
        attribution: String::new(),
        sha256: String::new(),
        is_user_asset: true,
    })
}

fn user_cursor_roots(cursors_dir: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(parent) = cursors_dir.parent() {
        let modern = parent.join("assets").join("cursors");
        if modern != cursors_dir && modern.is_dir() {
            roots.push(modern);
        }
    }
    if !cursors_dir.as_os_str().is_empty() && cursors_dir.is_dir() {
        roots.push(cursors_dir.to_path_buf());
    }
    roots
}

/// Resolves the on-disk wallpaper file referenced by `manifest.wallpaper_entry`, enforcing containment.
#[must_use]
pub fn resolve_theme_wallpaper_path(
    manifest: &ThemeManifest,
    themes_dir: Option<&Path>,
) -> Option<PathBuf> {
    let rel = manifest.wallpaper_entry.as_deref()?;
    validate_safe_relative_path(rel).ok()?;
    if let Some(td) = themes_dir {
        let unpacked_root = td.join("unpacked").join(&manifest.id);
        if unpacked_root.is_dir()
            && let Ok(cand) = validate_contained_path(&unpacked_root, rel)
            && cand.is_file()
        {
            return Some(cand);
        }
        if let Some(data_root) = td.parent() {
            let user_assets = data_root.join("assets");
            if user_assets.is_dir()
                && let Ok(cand) = validate_contained_path(&user_assets, rel)
                && cand.is_file()
            {
                return Some(cand);
            }
        }
    }
    let assets = resolve_bundled_assets_dir()?;
    let bundled = validate_contained_path(&assets, rel).ok()?;
    bundled.is_file().then_some(bundled)
}

/// Returns verified curated `.deskrtheme` bundles from read-only `assets/themes/`.
#[must_use]
pub fn curated_theme_library() -> Vec<ThemeLibraryItem> {
    static CACHED: OnceLock<Vec<ThemeLibraryItem>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            resolve_bundled_assets_dir()
                .map(|a| {
                    load_manifest_themes(
                        &a.join("themes"),
                        Some(STARTER_THEME_MANIFEST_SHA256),
                        false,
                    )
                })
                .unwrap_or_default()
        })
        .clone()
}

/// Returns curated full-stack theme manifests loaded from verified `assets/themes/*.deskrtheme` bundles.
#[must_use]
pub fn curated_library_themes() -> Vec<ThemeManifest> {
    curated_theme_library()
        .into_iter()
        .map(|t| t.manifest)
        .collect()
}

#[cfg(test)]
#[path = "asset_library_tests.rs"]
mod tests;
