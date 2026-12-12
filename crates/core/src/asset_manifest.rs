//! Typed external asset manifests and compiled-in SHA-256 pin verification.

use serde::{Deserialize, Serialize};

use crate::asset_security::{validate_safe_asset_id, validate_safe_relative_path};
pub use crate::asset_trust::{
    CATALOG_TRUST_SCHEMA_VERSION, CatalogTrustState, SignedCatalogEnvelope,
};
use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::sha256::{decode_hex_fixed, sha256_hex};

/// Current `manifest.json` schema version for external asset catalogs.
pub const ASSET_MANIFEST_SCHEMA_VERSION: u32 = 1;
/// Maximum allowed `manifest.json` file size (`512 KiB`).
pub const MAX_ASSET_MANIFEST_BYTES: usize = 512 * 1024;

/// Generic category manifest (`assets/{wallpapers,cursors,themes}/manifest.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetManifest<T> {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Asset category (`"wallpapers"`, `"cursors"`, or `"themes"`).
    pub category: String,
    /// Monotonic catalog version (`>= 1`).
    pub catalog_version: u64,
    /// Unix epoch timestamp (seconds) when the manifest was generated.
    pub published_at_epoch: u64,
    /// Ordered catalog entries.
    pub entries: Vec<T>,
}

/// Curated or user-catalog wallpaper entry with full provenance and integrity metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperManifestEntry {
    /// Stable ASCII asset slug (e.g. `"abyfjorden_milky_way"`).
    pub id: String,
    /// Human-readable title.
    pub title: String,
    /// Relative path under `wallpapers/` (e.g. `"abyfjorden_milky_way.webp"`).
    pub file: String,
    /// Relative thumbnail path under `wallpapers/` (e.g. `"thumbs/abyfjorden_milky_way.webp"`).
    pub thumb: String,
    /// Verified upstream source URL.
    pub source_url: String,
    /// Creator / photographer attribution.
    pub author: String,
    /// Verified SPDX license identifier (e.g. `"CC0-1.0"`).
    pub license: String,
    /// Canonical license URL.
    pub license_url: String,
    /// Required attribution notice (empty if not required).
    #[serde(default)]
    pub attribution: String,
    /// Lowercase 64-hex SHA-256 of `file`.
    pub sha256: String,
    /// Lowercase 64-hex SHA-256 of `thumb`.
    pub thumb_sha256: String,
    /// Pixel width of `file`.
    pub width: u32,
    /// Pixel height of `file`.
    pub height: u32,
    /// Visual tone tag (`"dark"`, `"dusk"`, `"light"`, `"neutral"`, `"warm"`).
    pub tone: String,
    /// Optional visual category slug (`"nature"`, `"city_night"`, `"space_aurora"`, etc.).
    #[serde(default)]
    pub category: String,
    /// Optional resolution tier badge (`"4K"`, `"1440p"`, `"1080p"`).
    #[serde(default)]
    pub quality_tier: String,
    /// Optional matched Day/Night counterpart wallpaper ID.
    #[serde(default)]
    pub pair_id: Option<String>,
}

/// Curated external Windows `.cur`/`.ani` cursor pack entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPackManifestEntry {
    /// Stable pack slug matching `<dir>/pack.toml`.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Relative pack directory under `cursors/`.
    pub dir: String,
    /// Relative preview strip path under `cursors/` (e.g. `"bibata_modern_classic/preview.webp"`).
    pub preview: String,
    /// Verified upstream repository or release URL.
    pub source_url: String,
    /// Author / copyright holder.
    pub author: String,
    /// Verified SPDX license (`"MIT"`, `"GPL-3.0"`, etc.).
    pub license: String,
    /// Canonical license URL.
    pub license_url: String,
    /// Attribution notice.
    #[serde(default)]
    pub attribution: String,
    /// Deterministic 64-hex SHA-256 over sorted pack files (`pack.toml`, `LICENSE`, cursor files).
    pub sha256: String,
    /// Lowercase 64-hex SHA-256 of `preview`.
    pub preview_sha256: String,
    /// Number of mapped Windows cursor roles (typically `17`).
    pub role_count: u16,
}

/// Curated `.deskrtheme` bundle entry under `assets/themes/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeManifestEntry {
    /// Stable theme slug matching `manifest.toml` inside the bundle.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Relative `.deskrtheme` filename under `themes/`.
    pub file: String,
    /// Relative preview thumbnail path under `themes/`.
    pub thumb: String,
    /// Upstream provenance URL.
    pub source_url: String,
    /// Author attribution.
    pub author: String,
    /// SPDX license expression.
    pub license: String,
    /// Canonical license URL.
    pub license_url: String,
    /// Attribution text.
    #[serde(default)]
    pub attribution: String,
    /// Lowercase 64-hex SHA-256 of `file`.
    pub sha256: String,
    /// Lowercase 64-hex SHA-256 of `thumb`.
    pub thumb_sha256: String,
    /// Paired wallpaper asset ID.
    pub wallpaper_id: String,
    /// Paired cursor pack ID.
    pub cursor_pack_id: String,
    /// Theme color mode (`"dark"`, `"light"`, `"system"`).
    pub theme_mode: String,
}

impl<T> AssetManifest<T>
where
    T: serde::de::DeserializeOwned,
{
    /// Parses a JSON manifest from bounded raw bytes and validates header metadata.
    pub fn parse_json_bytes(raw: &[u8], expected_category: &str) -> Result<Self, CoreError> {
        if raw.is_empty() || raw.len() > MAX_ASSET_MANIFEST_BYTES {
            return Err(val_err(
                "asset_manifest",
                "manifest.json empty or exceeds 512 KiB",
            ));
        }
        let text = std::str::from_utf8(raw)
            .map_err(|_| val_err("asset_manifest", "manifest.json is not valid UTF-8"))?;
        let clean = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let parsed: Self = serde_json::from_str(clean)
            .map_err(|e| CoreError::Serialization(format!("asset manifest decode: {e}")))?;
        if parsed.schema_version != ASSET_MANIFEST_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "asset_manifest",
                found: parsed.schema_version,
                expected: ASSET_MANIFEST_SCHEMA_VERSION,
            });
        }
        if parsed.category != expected_category || parsed.catalog_version == 0 {
            return Err(val_err(
                "asset_manifest",
                "category mismatch or zero catalog_version",
            ));
        }
        Ok(parsed)
    }
}

/// Validates every field of a [`WallpaperManifestEntry`].
pub fn validate_wallpaper_entry(e: &WallpaperManifestEntry) -> Result<(), CoreError> {
    validate_safe_asset_id(&e.id)?;
    validate_safe_relative_path(&e.file)?;
    validate_safe_relative_path(&e.thumb)?;
    validate_sha256_hex("wallpaper.sha256", &e.sha256)?;
    validate_sha256_hex("wallpaper.thumb_sha256", &e.thumb_sha256)?;
    validate_provenance_fields(
        &e.title,
        &e.author,
        &e.license,
        &e.source_url,
        &e.license_url,
    )?;
    if e.width == 0 || e.height == 0 || e.width > 8192 || e.height > 8192 {
        return Err(val_err("wallpaper.dims", "invalid wallpaper dimensions"));
    }
    if let Some(ref pid) = e.pair_id {
        validate_safe_asset_id(pid)?;
    }
    Ok(())
}

/// Validates every field of a [`CursorPackManifestEntry`].
pub fn validate_cursor_entry(e: &CursorPackManifestEntry) -> Result<(), CoreError> {
    validate_safe_asset_id(&e.id)?;
    validate_safe_relative_path(&e.dir)?;
    validate_safe_relative_path(&e.preview)?;
    validate_sha256_hex("cursor.sha256", &e.sha256)?;
    validate_sha256_hex("cursor.preview_sha256", &e.preview_sha256)?;
    validate_provenance_fields(
        &e.name,
        &e.author,
        &e.license,
        &e.source_url,
        &e.license_url,
    )?;
    if e.role_count == 0 || e.role_count > 32 {
        return Err(val_err("cursor.role_count", "invalid cursor role_count"));
    }
    Ok(())
}

/// Validates every field of a [`ThemeManifestEntry`].
pub fn validate_theme_entry(e: &ThemeManifestEntry) -> Result<(), CoreError> {
    validate_safe_asset_id(&e.id)?;
    validate_safe_relative_path(&e.file)?;
    validate_safe_relative_path(&e.thumb)?;
    validate_safe_asset_id(&e.wallpaper_id)?;
    validate_safe_asset_id(&e.cursor_pack_id)?;
    validate_sha256_hex("theme.sha256", &e.sha256)?;
    validate_sha256_hex("theme.thumb_sha256", &e.thumb_sha256)?;
    validate_provenance_fields(
        &e.name,
        &e.author,
        &e.license,
        &e.source_url,
        &e.license_url,
    )?;
    Ok(())
}

fn validate_provenance_fields(
    label: &str,
    author: &str,
    license: &str,
    source_url: &str,
    license_url: &str,
) -> Result<(), CoreError> {
    if label.trim().is_empty()
        || author.trim().is_empty()
        || license.trim().is_empty()
        || !source_url.starts_with("https://")
        || !license_url.starts_with("https://")
    {
        return Err(val_err(
            "asset.provenance",
            "missing required title, author, license, or https provenance URL",
        ));
    }
    Ok(())
}

fn validate_sha256_hex(field: &'static str, hex: &str) -> Result<(), CoreError> {
    if decode_hex_fixed::<32>(hex).is_none() {
        return Err(val_err(field, "expected 64-character hex SHA-256 digest"));
    }
    Ok(())
}

/// Verifies raw manifest bytes against a compiled-in lowercase hex SHA-256 pin.
pub fn verify_pinned_manifest_bytes(raw: &[u8], expected_sha256: &str) -> Result<(), CoreError> {
    validate_sha256_hex("asset.pin", expected_sha256)?;
    let actual = sha256_hex(raw);
    if !actual.eq_ignore_ascii_case(expected_sha256) {
        return Err(val_err(
            "asset.pin",
            "manifest SHA-256 does not match compiled-in pin",
        ));
    }
    Ok(())
}
