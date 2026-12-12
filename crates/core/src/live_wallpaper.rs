//! Live video wallpaper manifest schema, container header verification, and validation.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::asset_security::{validate_safe_asset_id, validate_safe_relative_path};
use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::sha256::decode_hex_fixed;

/// Maximum permitted live wallpaper video file size (`50 MiB`).
pub const MAX_LIVE_VIDEO_BYTES: usize = 50 * 1024 * 1024;
/// Minimum allowed live wallpaper FPS cap (`15` fps).
pub const MIN_LIVE_FPS_CAP: u16 = 15;
/// Maximum allowed live wallpaper FPS cap (`60` fps).
pub const MAX_LIVE_FPS_CAP: u16 = 60;

/// Supported hardware-decodable live wallpaper container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoContainerKind {
    /// ISO Base Media File Format (`.mp4` / `.m4v`, `ftyp` box).
    Mp4,
    /// Matroska / WebM container (`.webm`, EBML magic `1A 45 DF A3`).
    Webm,
}

/// Curated or downloaded live wallpaper manifest entry (`assets/live_wallpapers/manifest.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveWallpaperManifestEntry {
    /// Stable ASCII asset slug (e.g. `"lujiazui_neon_night"`).
    pub id: String,
    /// Human-readable title.
    pub title: String,
    /// Relative `.mp4`/`.webm` path under `live_wallpapers/`.
    pub video_file: String,
    /// Relative static fallback poster WebP path under `live_wallpapers/`.
    pub poster: String,
    /// Relative `480x270` thumbnail WebP path under `live_wallpapers/`.
    pub thumb: String,
    /// Verified upstream provenance URL.
    pub source_url: String,
    /// Creator / agency attribution.
    pub author: String,
    /// Verified SPDX / Public Domain license tag.
    pub license: String,
    /// Canonical license URL.
    pub license_url: String,
    /// Attribution notice.
    #[serde(default)]
    pub attribution: String,
    /// Lowercase 64-hex SHA-256 digest of `video_file`.
    pub sha256: String,
    /// Lowercase 64-hex SHA-256 digest of `poster`.
    pub poster_sha256: String,
    /// Lowercase 64-hex SHA-256 digest of `thumb`.
    pub thumb_sha256: String,
    /// Video width in pixels.
    pub width: u32,
    /// Video height in pixels.
    pub height: u32,
    /// Encoded frames per second.
    pub fps: u16,
    /// Seamless loop clip duration in milliseconds.
    pub duration_ms: u32,
    /// Exact video file size in bytes.
    pub file_size_bytes: u64,
    /// Category slug (`"city_night"`, `"ocean"`, `"space_aurora"`, `"dark_oled"`, etc.).
    #[serde(default)]
    pub category: String,
    /// Visual tone tag (`"dark"`, `"dusk"`, `"light"`, `"neutral"`, `"warm"`).
    pub tone: String,
    /// Quality tier badge (`"Live"`).
    #[serde(default)]
    pub quality_tier: String,
}

/// Validates every field of a [`LiveWallpaperManifestEntry`].
pub fn validate_live_wallpaper_entry(e: &LiveWallpaperManifestEntry) -> Result<(), CoreError> {
    validate_safe_asset_id(&e.id)?;
    validate_safe_relative_path(&e.video_file)?;
    validate_safe_relative_path(&e.poster)?;
    validate_safe_relative_path(&e.thumb)?;
    if decode_hex_fixed::<32>(&e.sha256).is_none()
        || decode_hex_fixed::<32>(&e.poster_sha256).is_none()
        || decode_hex_fixed::<32>(&e.thumb_sha256).is_none()
    {
        return Err(val_err(
            "live_wallpaper.sha256",
            "expected 64-character hex SHA-256 digests",
        ));
    }
    if e.title.trim().is_empty()
        || e.author.trim().is_empty()
        || e.license.trim().is_empty()
        || !e.source_url.starts_with("https://")
        || !e.license_url.starts_with("https://")
    {
        return Err(val_err(
            "live_wallpaper.provenance",
            "missing required title, author, license, or https provenance URL",
        ));
    }
    if e.width == 0
        || e.height == 0
        || e.width > 4096
        || e.height > 4096
        || e.fps == 0
        || e.fps > 120
        || e.file_size_bytes == 0
        || e.file_size_bytes > MAX_LIVE_VIDEO_BYTES as u64
    {
        return Err(val_err(
            "live_wallpaper.bounds",
            "invalid live wallpaper dimensions, fps, or file size",
        ));
    }
    Ok(())
}

/// Returns `true` when `path` ends with a supported local live wallpaper video extension.
#[must_use]
pub fn is_supported_live_video_extension(path: &str) -> bool {
    let Some((_, ext)) = path.rsplit_once('.') else {
        return false;
    };
    matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "m4v" | "webm")
}

/// Validates raw video header bytes (`MP4 ftyp` or `WebM EBML`) before passing to Media Foundation.
pub fn inspect_video_header(bytes: &[u8]) -> Result<VideoContainerKind, CoreError> {
    if bytes.len() < 12 {
        return Err(val_err("video.header", "video file truncated"));
    }
    if &bytes[4..8] == b"ftyp" {
        let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        if !(12..=4096).contains(&box_size) {
            return Err(val_err("video.mp4", "invalid MP4 ftyp box size"));
        }
        return Ok(VideoContainerKind::Mp4);
    }
    if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Ok(VideoContainerKind::Webm);
    }
    Err(val_err(
        "video.format",
        "unsupported or malformed video container header (expected MP4 or WebM)",
    ))
}

/// Pre-validates a video file on disk (regular non-symlink, `<= 50 MiB`, valid MP4/WebM header).
pub fn inspect_video_file_header(path: &Path) -> Result<VideoContainerKind, CoreError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| val_err("video.io", &format!("stat video failed: {e}")))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(val_err(
            "video.io",
            "video must be a regular non-symlink file",
        ));
    }
    let file_len = usize::try_from(meta.len())
        .map_err(|_| val_err("video.size", "video file size overflow"))?;
    if !(12..=MAX_LIVE_VIDEO_BYTES).contains(&file_len) {
        return Err(val_err(
            "video.size",
            "video file empty or exceeds 50 MiB limit",
        ));
    }
    let mut f =
        File::open(path).map_err(|e| val_err("video.io", &format!("open video failed: {e}")))?;
    let mut head = [0u8; 64];
    let n = f
        .read(&mut head)
        .map_err(|e| val_err("video.io", &format!("read video header failed: {e}")))?;
    inspect_video_header(&head[..n])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_header_and_extension_validation_accept_mp4_webm_and_reject_garbage() {
        let mp4 = [
            0x00, 0x00, 0x00, 0x18, b'f', b't', b'y', b'p', b'i', b's', b'o', b'm',
        ];
        assert_eq!(inspect_video_header(&mp4), Ok(VideoContainerKind::Mp4));
        let webm = [
            0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01, 0, 0, 0,
        ];
        assert_eq!(inspect_video_header(&webm), Ok(VideoContainerKind::Webm));
        assert!(inspect_video_header(b"not a valid video").is_err());
        assert!(is_supported_live_video_extension("loop.MP4"));
        assert!(is_supported_live_video_extension("scene.webm"));
        assert!(!is_supported_live_video_extension("photo.webp"));
    }

    #[test]
    fn live_wallpaper_entry_validates_bounds_and_provenance() {
        let entry = LiveWallpaperManifestEntry {
            id: "lujiazui_neon_night".into(),
            title: "Shanghai Neon Skyline".into(),
            video_file: "lujiazui_neon_night.mp4".into(),
            poster: "posters/lujiazui_neon_night.webp".into(),
            thumb: "thumbs/lujiazui_neon_night.webp".into(),
            source_url: "https://commons.wikimedia.org/wiki/File:Test.webm".into(),
            author: "Wikimedia Commons".into(),
            license: "CC0-1.0".into(),
            license_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
            attribution: String::new(),
            sha256: "aa".repeat(32),
            poster_sha256: "bb".repeat(32),
            thumb_sha256: "cc".repeat(32),
            width: 1920,
            height: 1080,
            fps: 30,
            duration_ms: 9_000,
            file_size_bytes: 3_200_000,
            category: "city_night".into(),
            tone: "dark".into(),
            quality_tier: "Live".into(),
        };
        assert!(validate_live_wallpaper_entry(&entry).is_ok());

        let mut bad = entry;
        bad.file_size_bytes = (MAX_LIVE_VIDEO_BYTES as u64) + 1;
        assert!(validate_live_wallpaper_entry(&bad).is_err());
    }
}
