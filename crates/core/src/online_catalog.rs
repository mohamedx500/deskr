//! On-demand online asset catalog schema, strict HTTPS host allowlist, and download progress types.

use serde::{Deserialize, Serialize};

use crate::asset_security::{
    MAX_IMAGE_FILE_BYTES, validate_safe_asset_id, validate_safe_relative_path,
};
use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::live_wallpaper::MAX_LIVE_VIDEO_BYTES;
use crate::sha256::decode_hex_fixed;

/// Maximum permitted online cursor pack ZIP download size (`16 MiB`).
pub const MAX_ONLINE_CURSOR_ZIP_BYTES: usize = 16 * 1024 * 1024;

/// Strictly allowlisted HTTPS CDN hosts permitted for on-demand Deskr asset downloads.
pub const ALLOWED_CATALOG_HOSTS: &[&str] = &[
    "upload.wikimedia.org",
    "images-assets.nasa.gov",
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// Asset class inside `assets/catalog/online_catalog.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnlineAssetKind {
    /// High-resolution static wallpaper downloaded into `%LOCALAPPDATA%\deskr\assets\wallpapers\`.
    Wallpaper,
    /// Looping MP4/WebM live wallpaper downloaded into `%LOCALAPPDATA%\deskr\assets\live_wallpapers\`.
    LiveWallpaper,
    /// Open-source `.zip` cursor pack extracted into `%LOCALAPPDATA%\deskr\assets\cursors\<id>\`.
    CursorPack,
}

/// Verified remote catalog item with real SHA-256 digest and redistribution-safe provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnlineCatalogEntry {
    /// Stable ASCII asset slug.
    pub id: String,
    /// Asset kind (`wallpaper`, `live_wallpaper`, `cursor_pack`).
    pub kind: OnlineAssetKind,
    /// Human-readable display title.
    pub title: String,
    /// Category slug (`nature`, `landscapes`, `city_night`, `automotive`, `minimal`, `space_aurora`, `architecture`, `dark_oled`, `live_wallpapers`, `cursors`).
    pub category: String,
    /// Quality tier badge (`1080p`, `1440p`, `4K`, `Live`, `HD`).
    pub quality_tier: String,
    /// Direct HTTPS download URL on an allowlisted host.
    pub download_url: String,
    /// Direct HTTPS preview thumbnail URL.
    pub preview_url: String,
    /// Optional bundled local WebP preview relative to `assets/catalog/`.
    #[serde(default)]
    pub local_preview: Option<String>,
    /// Safe destination filename under user assets storage.
    pub file_name: String,
    /// Exact expected upstream file size in bytes.
    pub file_size_bytes: u64,
    /// Exact expected lowercase 64-hex SHA-256 of the downloaded upstream artifact.
    pub sha256: String,
    /// Pixel width of the asset or preview.
    pub width: u32,
    /// Pixel height of the asset or preview.
    pub height: u32,
    /// Visual tone (`dark`, `dusk`, `light`, `neutral`, `warm`).
    pub tone: String,
    /// Creator / photographer / publisher attribution.
    pub author: String,
    /// SPDX license identifier or `Public-Domain`.
    pub license: String,
    /// Canonical license URL.
    pub license_url: String,
    /// Upstream provenance page URL.
    pub source_url: String,
    /// Full attribution string.
    #[serde(default)]
    pub attribution: String,
    /// Optional archive subdirectory prefix for open-source Windows cursor ZIP releases.
    #[serde(default)]
    pub cursor_zip_prefix: Option<String>,
}

/// Current lifecycle phase of a background on-demand catalog download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogDownloadPhase {
    /// Queued waiting for worker slot.
    Queued,
    /// Streaming bytes over TLS 1.2/1.3 WinHTTP.
    Downloading,
    /// Computing SHA-256 and validating binary/media headers.
    Verifying,
    /// Extracting or atomically moving into `%LOCALAPPDATA%\deskr\assets\`.
    Installing,
    /// Verified and installed on disk.
    Completed,
    /// Failed validation, network transfer, or integrity check.
    Failed,
}

/// Live progress snapshot for an online catalog asset download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogDownloadProgress {
    /// Target online catalog asset ID.
    pub asset_id: String,
    /// Current download/install phase.
    pub phase: CatalogDownloadPhase,
    /// Bytes received so far.
    pub bytes_downloaded: u64,
    /// Expected total bytes (`0` if unknown).
    pub total_bytes: u64,
    /// Final installed path on disk when `phase == Completed`.
    #[serde(default)]
    pub installed_path: Option<String>,
    /// Human-readable error message when `phase == Failed`.
    #[serde(default)]
    pub error: Option<String>,
}

/// Parses and validates an allowlisted HTTPS catalog URL into `(host, path_and_query)`.
pub fn parse_allowed_catalog_https_url(url: &str) -> Result<(String, String), CoreError> {
    if url.len() > 1024 || url.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(val_err(
            "catalog.url",
            "catalog URL too long or contains control/whitespace characters",
        ));
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(val_err("catalog.url", "catalog downloads require https://"));
    };
    let Some(slash) = rest.find('/') else {
        return Err(val_err("catalog.url", "catalog URL missing path component"));
    };
    let host = &rest[..slash];
    let path = &rest[slash..];
    if host.contains('@') || host.contains(':') || path.len() < 2 {
        return Err(val_err(
            "catalog.url",
            "rejected userinfo, explicit port, or empty path in catalog URL",
        ));
    }
    let lower_host = host.to_ascii_lowercase();
    if !ALLOWED_CATALOG_HOSTS.contains(&lower_host.as_str()) {
        return Err(val_err(
            "catalog.host",
            "download host is not in Deskr's allowlisted open-source asset CDNs",
        ));
    }
    Ok((lower_host, path.to_owned()))
}

/// Returns the maximum permitted download byte cap for `kind`.
#[must_use]
pub const fn max_bytes_for_online_kind(kind: OnlineAssetKind) -> usize {
    match kind {
        OnlineAssetKind::Wallpaper => MAX_IMAGE_FILE_BYTES,
        OnlineAssetKind::LiveWallpaper => MAX_LIVE_VIDEO_BYTES,
        OnlineAssetKind::CursorPack => MAX_ONLINE_CURSOR_ZIP_BYTES,
    }
}

/// Validates all fields, provenance, SHA-256 format, size cap, and allowlisted HTTPS host.
pub fn validate_online_catalog_entry(e: &OnlineCatalogEntry) -> Result<(), CoreError> {
    validate_safe_asset_id(&e.id)?;
    validate_safe_relative_path(&e.file_name)?;
    if let Some(ref lp) = e.local_preview {
        validate_safe_relative_path(lp)?;
    }
    let _ = parse_allowed_catalog_https_url(&e.download_url)?;
    if decode_hex_fixed::<32>(&e.sha256).is_none() || e.sha256.chars().all(|c| c == '0') {
        return Err(val_err(
            "catalog.sha256",
            "expected non-zero 64-hex SHA-256 digest",
        ));
    }
    let cap = max_bytes_for_online_kind(e.kind) as u64;
    if e.file_size_bytes == 0 || e.file_size_bytes > cap {
        return Err(val_err(
            "catalog.size",
            "entry file_size_bytes exceeds security limit for asset kind",
        ));
    }
    if e.title.trim().is_empty()
        || e.author.trim().is_empty()
        || e.license.trim().is_empty()
        || !e.source_url.starts_with("https://")
        || !e.license_url.starts_with("https://")
    {
        return Err(val_err(
            "catalog.provenance",
            "missing required title, author, license, or https provenance URL",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_approved_cdns_and_blocks_http_ports_and_unknown_hosts() {
        let (h, p) = parse_allowed_catalog_https_url(
            "https://upload.wikimedia.org/wikipedia/commons/a/aa/Photo.jpg",
        )
        .expect("wikimedia");
        assert_eq!(h, "upload.wikimedia.org");
        assert_eq!(p, "/wikipedia/commons/a/aa/Photo.jpg");

        assert!(
            parse_allowed_catalog_https_url("https://images-assets.nasa.gov/image/a/a~orig.jpg")
                .is_ok()
        );
        assert!(
            parse_allowed_catalog_https_url("https://objects.githubusercontent.com/dl/pack.zip")
                .is_ok()
        );
        assert!(parse_allowed_catalog_https_url("http://upload.wikimedia.org/a.jpg").is_err());
        assert!(parse_allowed_catalog_https_url("https://evil.example/a.jpg").is_err());
        assert!(
            parse_allowed_catalog_https_url("https://upload.wikimedia.org:8443/a.jpg").is_err()
        );
        assert!(
            parse_allowed_catalog_https_url("https://user@upload.wikimedia.org/a.jpg").is_err()
        );
    }

    #[test]
    fn online_entry_rejects_placeholder_hash_and_oversized_downloads() {
        let mut e = OnlineCatalogEntry {
            id: "iss_orbital_aurora".into(),
            kind: OnlineAssetKind::Wallpaper,
            title: "ISS Orbital Aurora".into(),
            category: "space_aurora".into(),
            quality_tier: "4K".into(),
            download_url: "https://images-assets.nasa.gov/image/iss039e018322/iss039e018322~orig.jpg"
                .into(),
            preview_url: "https://images-assets.nasa.gov/image/iss039e018322/iss039e018322~medium.jpg"
                .into(),
            local_preview: Some("previews/iss_orbital_aurora.webp".into()),
            file_name: "iss_orbital_aurora.jpg".into(),
            file_size_bytes: 2_500_000,
            sha256: "ab".repeat(32),
            width: 4256,
            height: 2832,
            tone: "dark".into(),
            author: "NASA".into(),
            license: "Public-Domain".into(),
            license_url: "https://www.nasa.gov/nasa-brand-center/images-and-media/".into(),
            source_url: "https://images.nasa.gov/details/iss039e018322".into(),
            attribution: String::new(),
            cursor_zip_prefix: None,
        };
        assert!(validate_online_catalog_entry(&e).is_ok());

        e.sha256 = "0".repeat(64);
        assert!(validate_online_catalog_entry(&e).is_err());
        e.sha256 = "ab".repeat(32);
        e.file_size_bytes = (MAX_IMAGE_FILE_BYTES as u64) + 1;
        assert!(validate_online_catalog_entry(&e).is_err());
    }
}
