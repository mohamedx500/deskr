//! Sandboxed `deskr-asset://` custom URI protocol serving verified local media strictly within approved roots.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use deskr_core::{
    StoragePaths, WallpaperMode, inspect_image_file_header, inspect_video_file_header,
    resolve_bundled_assets_dir, validate_contained_path,
};
use deskr_platform::{WallpaperPosition, WallpaperQuery};
use deskr_platform_windows::wallpaper_query::WindowsWallpaperQuery;
use tauri::http::{Request, Response, StatusCode, header};

use crate::ipc_bridge::read_config_or_default;

const MAX_SVG_BYTES: usize = 256 * 1024;
const MAX_SYSTEM_WALLPAPER_BYTES: u64 = 32 * 1024 * 1024;
const MAX_VIDEO_RANGE_CHUNK: u64 = 2 * 1024 * 1024;

/// Resolved metadata for the user's actual current Windows desktop wallpaper.
#[derive(Debug, Clone)]
pub struct ResolvedSystemWallpaper {
    pub path: Option<PathBuf>,
    pub mtime_secs: u64,
    pub file_size: u64,
    pub bg_color_rgb: u32,
    pub fit: &'static str,
}

/// Queries the user's real active Windows desktop wallpaper (non-mutating, zero arbitrary paths).
#[must_use]
pub fn resolve_current_desktop_wallpaper(paths: &StoragePaths) -> ResolvedSystemWallpaper {
    let mut bg_color_rgb = 0x0b0e14u32;
    let mut fit = "fill";
    let mut os_path: Option<PathBuf> = None;

    if let Ok(monitors) = WindowsWallpaperQuery.query_monitor_wallpapers() {
        let primary = monitors
            .iter()
            .find(|m| m.bounds_px.x == 0 && m.bounds_px.y == 0)
            .or_else(|| monitors.iter().find(|m| m.image_path.is_some()))
            .or_else(|| monitors.first());
        if let Some(mon) = primary {
            bg_color_rgb = mon.bg_color_rgb;
            fit = wallpaper_position_css(mon.position);
            os_path = mon.image_path.clone();
        }
    }

    let cfg = read_config_or_default(&paths.config_toml);
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if cfg.wallpaper.mode == WallpaperMode::LiveVideo
        && let Some(poster) = cfg.wallpaper.live_poster_path.as_deref()
        && !poster.trim().is_empty()
    {
        candidates.push(PathBuf::from(poster));
    }
    if let Some(p) = os_path {
        candidates.push(p);
    }
    if let Some(transcoded) = windows_transcoded_wallpaper_path() {
        candidates.push(transcoded);
    }
    if let Some(default_img) = cfg.wallpaper.default_image.as_deref()
        && !default_img.trim().is_empty()
    {
        candidates.push(PathBuf::from(default_img));
    }

    for cand in candidates {
        if let Some((mtime_secs, file_size, _mime)) = probe_verified_wallpaper_file(&cand) {
            return ResolvedSystemWallpaper {
                path: Some(cand),
                mtime_secs,
                file_size,
                bg_color_rgb,
                fit,
            };
        }
    }

    ResolvedSystemWallpaper {
        path: None,
        mtime_secs: 0,
        file_size: 0,
        bg_color_rgb,
        fit,
    }
}

fn windows_transcoded_wallpaper_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    let p = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Themes")
        .join("TranscodedWallpaper");
    p.is_file().then_some(p)
}

fn probe_verified_wallpaper_file(path: &Path) -> Option<(u64, u64, &'static str)> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let len = meta.len();
    if len == 0 || len > MAX_SYSTEM_WALLPAPER_BYTES {
        return None;
    }
    let mut f = File::open(path).ok()?;
    let mut magic = [0u8; 16];
    let n = f.read(&mut magic).ok()?;
    let mime = detect_image_mime_from_magic(&magic[..n])?;
    let mtime_secs = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some((mtime_secs, len, mime))
}

fn detect_image_mime_from_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"BM") {
        Some("image/bmp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

const fn wallpaper_position_css(pos: WallpaperPosition) -> &'static str {
    match pos {
        WallpaperPosition::Center => "center",
        WallpaperPosition::Tile => "tile",
        WallpaperPosition::Stretch => "stretch",
        WallpaperPosition::Fit => "fit",
        WallpaperPosition::Fill => "fill",
        WallpaperPosition::Span => "span",
    }
}

/// Converts an on-disk path inside an approved Deskr asset root into a `http://deskr-asset.localhost/...` URL.
#[must_use]
pub fn asset_url_for_path(path: &Path, paths: &StoragePaths) -> Option<String> {
    let canon_target = fs::canonicalize(path).ok()?;
    let scopes: [(&str, Option<PathBuf>); 4] = [
        ("bundled", resolve_bundled_assets_dir()),
        ("user", Some(paths.assets_dir.clone())),
        ("cursors", Some(paths.cursors_dir.clone())),
        ("themes", Some(paths.themes_dir.clone())),
    ];
    for (scope, root_opt) in scopes {
        let Some(root) = root_opt else { continue };
        let Ok(canon_root) = fs::canonicalize(&root) else {
            continue;
        };
        if let Ok(rel) = canon_target.strip_prefix(&canon_root) {
            let mut parts = Vec::new();
            for comp in rel.components() {
                let s = comp.as_os_str().to_str()?;
                parts.push(percent_encode_segment(s));
            }
            if !parts.is_empty() {
                return Some(format!(
                    "http://deskr-asset.localhost/{scope}/{}",
                    parts.join("/")
                ));
            }
        }
    }
    None
}

/// Handles `deskr-asset://` protocol requests with strict containment, extension, header, and HTTP Range checks.
pub fn handle_asset_request(request: &Request<Vec<u8>>, paths: &StoragePaths) -> Response<Vec<u8>> {
    let raw_path = request.uri().path();
    if raw_path == "/system/current-wallpaper" {
        return serve_current_system_wallpaper(paths);
    }

    let (safe_path, mime) = match resolve_verified_asset(raw_path, paths) {
        Ok(resolved) => resolved,
        Err(status) => return empty_response(status),
    };
    let Ok(meta) = fs::metadata(&safe_path) else {
        return empty_response(StatusCode::NOT_FOUND);
    };
    let total_len = meta.len();

    if let Some(range_hdr) = request
        .headers()
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
    {
        return serve_byte_range(&safe_path, mime, total_len, range_hdr);
    }

    match fs::read(&safe_path) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_LENGTH, bytes.len().to_string())
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .header("X-Content-Type-Options", "nosniff")
            .body(bytes)
            .unwrap_or_else(|_| empty_response(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(_) => empty_response(StatusCode::NOT_FOUND),
    }
}

fn serve_current_system_wallpaper(paths: &StoragePaths) -> Response<Vec<u8>> {
    let resolved = resolve_current_desktop_wallpaper(paths);
    let Some(path) = resolved.path else {
        return empty_response(StatusCode::NOT_FOUND);
    };
    let Some((_, _, mime)) = probe_verified_wallpaper_file(&path) else {
        return empty_response(StatusCode::FORBIDDEN);
    };
    match fs::read(&path) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CONTENT_LENGTH, bytes.len().to_string())
            .header(header::CACHE_CONTROL, "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .body(bytes)
            .unwrap_or_else(|_| empty_response(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(_) => empty_response(StatusCode::NOT_FOUND),
    }
}

fn serve_byte_range(
    path: &Path,
    mime: &'static str,
    total_len: u64,
    range_hdr: &str,
) -> Response<Vec<u8>> {
    let Some((start, mut end)) = parse_http_byte_range(range_hdr, total_len) else {
        return Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{total_len}"))
            .body(Vec::new())
            .unwrap_or_else(|_| empty_response(StatusCode::RANGE_NOT_SATISFIABLE));
    };
    if mime.starts_with("video/") && end.saturating_sub(start) >= MAX_VIDEO_RANGE_CHUNK {
        end = start
            .saturating_add(MAX_VIDEO_RANGE_CHUNK - 1)
            .min(total_len - 1);
    }
    let chunk_len = end.saturating_sub(start).saturating_add(1);
    let Ok(mut file) = File::open(path) else {
        return empty_response(StatusCode::NOT_FOUND);
    };
    if file.seek(SeekFrom::Start(start)).is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let mut buf = Vec::with_capacity(chunk_len as usize);
    if file.take(chunk_len).read_to_end(&mut buf).is_err() {
        return empty_response(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let actual_end = start.saturating_add(buf.len() as u64).saturating_sub(1);
    Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{actual_end}/{total_len}"),
        )
        .header(header::CONTENT_LENGTH, buf.len().to_string())
        .header(header::CACHE_CONTROL, "public, max-age=3600")
        .header("X-Content-Type-Options", "nosniff")
        .body(buf)
        .unwrap_or_else(|_| empty_response(StatusCode::INTERNAL_SERVER_ERROR))
}

fn parse_http_byte_range(range_hdr: &str, total_len: u64) -> Option<(u64, u64)> {
    if total_len == 0 {
        return None;
    }
    let spec = range_hdr.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start_s, end_s) = first.split_once('-')?;
    if start_s.is_empty() {
        let suffix: u64 = end_s.trim().parse().ok()?;
        if suffix == 0 {
            return None;
        }
        let start = total_len.saturating_sub(suffix);
        return Some((start, total_len - 1));
    }
    let start: u64 = start_s.trim().parse().ok()?;
    if start >= total_len {
        return None;
    }
    let end = if end_s.trim().is_empty() {
        total_len - 1
    } else {
        let parsed: u64 = end_s.trim().parse().ok()?;
        parsed.min(total_len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn resolve_verified_asset(
    raw_path: &str,
    paths: &StoragePaths,
) -> Result<(PathBuf, &'static str), StatusCode> {
    let trimmed = raw_path.trim_start_matches('/');
    let (scope, encoded_rel) = trimmed.split_once('/').ok_or(StatusCode::BAD_REQUEST)?;
    let rel = percent_decode(encoded_rel).ok_or(StatusCode::BAD_REQUEST)?;

    let root = match scope {
        "bundled" => resolve_bundled_assets_dir().ok_or(StatusCode::NOT_FOUND)?,
        "user" => paths.assets_dir.clone(),
        "cursors" => paths.cursors_dir.clone(),
        "themes" => paths.themes_dir.clone(),
        _ => return Err(StatusCode::FORBIDDEN),
    };
    if !root.is_dir() {
        return Err(StatusCode::NOT_FOUND);
    }

    let safe_path = validate_contained_path(&root, &rel).map_err(|_| StatusCode::FORBIDDEN)?;
    let mime = allowed_media_mime(&safe_path).ok_or(StatusCode::FORBIDDEN)?;

    if mime == "image/svg+xml" {
        let meta = fs::symlink_metadata(&safe_path).map_err(|_| StatusCode::NOT_FOUND)?;
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_SVG_BYTES as u64 {
            return Err(StatusCode::FORBIDDEN);
        }
    } else if mime.starts_with("video/") {
        inspect_video_file_header(&safe_path).map_err(|_| StatusCode::FORBIDDEN)?;
    } else {
        inspect_image_file_header(&safe_path).map_err(|_| StatusCode::FORBIDDEN)?;
    }

    Ok((safe_path, mime))
}

#[cfg(test)]
fn resolve_and_read_asset(
    raw_path: &str,
    paths: &StoragePaths,
) -> Result<(Vec<u8>, &'static str), StatusCode> {
    let (safe_path, mime) = resolve_verified_asset(raw_path, paths)?;
    let bytes = fs::read(&safe_path).map_err(|_| StatusCode::NOT_FOUND)?;
    Ok((bytes, mime))
}

fn allowed_media_mime(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "webp" => Some("image/webp"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "bmp" => Some("image/bmp"),
        "gif" => Some("image/gif"),
        "svg" => Some("image/svg+xml"),
        "mp4" | "m4v" => Some("video/mp4"),
        "webm" => Some("video/webm"),
        _ => None,
    }
}

fn empty_response(status: StatusCode) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .body(Vec::new())
        .unwrap_or_else(|_| Response::new(Vec::new()))
}

fn percent_encode_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for b in seg.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(input: &str) -> Option<String> {
    let raw = input.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0usize;
    while i < raw.len() {
        if raw[i] == b'%' {
            if i + 2 >= raw.len() {
                return None;
            }
            let hi = hex_val(raw[i + 1])?;
            let lo = hex_val(raw[i + 2])?;
            let byte = (hi << 4) | lo;
            if byte == 0 {
                return None;
            }
            out.push(byte);
            i += 3;
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

const fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_non_media_and_invalid_scopes() {
        let tmp = std::env::temp_dir().join(format!("deskr_proto_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let paths = StoragePaths::from_root(tmp.clone(), false);
        fs::create_dir_all(&paths.assets_dir).expect("mkdir");
        fs::write(paths.assets_dir.join("secret.txt"), b"nope").expect("write");

        assert_eq!(
            resolve_and_read_asset("/user/../config.toml", &paths).unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            resolve_and_read_asset("/user/secret.txt", &paths).unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            resolve_and_read_asset("/evil/test.webp", &paths).unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            resolve_and_read_asset("/system/current-wallpaper/../../secret.txt", &paths)
                .unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            detect_image_mime_from_magic(b"\xFF\xD8\xFF\xE0"),
            Some("image/jpeg")
        );
        assert_eq!(
            detect_image_mime_from_magic(b"\x89PNG\r\n\x1a\n"),
            Some("image/png")
        );
        assert_eq!(
            detect_image_mime_from_magic(b"RIFF\x00\x00\x00\x00WEBP"),
            Some("image/webp")
        );
        assert_eq!(detect_image_mime_from_magic(b"not-an-image"), None);

        // Verify valid bundled starter WebP thumbnail resolves with exact MIME and round-trips URL.
        if let Some(bundled) = resolve_bundled_assets_dir() {
            let thumb = bundled.join("wallpapers/thumbs/abyfjorden_milky_way.webp");
            let url = asset_url_for_path(&thumb, &paths).expect("bundled thumb url");
            assert_eq!(
                url,
                "http://deskr-asset.localhost/bundled/wallpapers/thumbs/abyfjorden_milky_way.webp"
            );
            let (bytes, mime) = resolve_and_read_asset(
                "/bundled/wallpapers/thumbs/abyfjorden_milky_way.webp",
                &paths,
            )
            .expect("serve bundled webp thumb");
            assert_eq!(mime, "image/webp");
            assert!(bytes.starts_with(b"RIFF"));

            // Verify bundled live wallpaper MP4 supports Range (206 Partial Content) streaming.
            let mp4 = bundled.join("live_wallpapers/solar_corona_oled.mp4");
            if mp4.is_file() {
                let mp4_url = asset_url_for_path(&mp4, &paths).expect("bundled mp4 url");
                assert_eq!(
                    mp4_url,
                    "http://deskr-asset.localhost/bundled/live_wallpapers/solar_corona_oled.mp4"
                );
                let req = Request::builder()
                    .uri("http://deskr-asset.localhost/bundled/live_wallpapers/solar_corona_oled.mp4")
                    .header(header::RANGE, "bytes=0-1023")
                    .body(Vec::new())
                    .expect("build range request");
                let resp = handle_asset_request(&req, &paths);
                assert_eq!(resp.status(), StatusCode::PARTIAL_CONTENT);
                assert_eq!(
                    resp.headers()
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok()),
                    Some("video/mp4")
                );
                assert_eq!(
                    resp.headers()
                        .get(header::ACCEPT_RANGES)
                        .and_then(|v| v.to_str().ok()),
                    Some("bytes")
                );
                assert_eq!(resp.body().len(), 1024);
                assert!(resp.body().windows(4).any(|w| w == b"ftyp"));
            }
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
