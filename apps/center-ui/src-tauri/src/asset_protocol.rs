//! Sandboxed `deskr-asset://` custom URI protocol serving verified local media strictly within approved roots.

use std::fs;
use std::path::{Path, PathBuf};

use deskr_core::{
    StoragePaths, inspect_image_file_header, resolve_bundled_assets_dir, validate_contained_path,
};
use tauri::http::{Request, Response, StatusCode, header};

const MAX_SVG_BYTES: usize = 256 * 1024;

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

/// Handles `deskr-asset://` protocol requests with strict containment, extension, and header checks.
pub fn handle_asset_request(request: &Request<Vec<u8>>, paths: &StoragePaths) -> Response<Vec<u8>> {
    match resolve_and_read_asset(request.uri().path(), paths) {
        Ok((bytes, mime)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "public, max-age=3600")
            .header("X-Content-Type-Options", "nosniff")
            .body(bytes)
            .unwrap_or_else(|_| empty_response(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(status) => empty_response(status),
    }
}

fn resolve_and_read_asset(raw_path: &str, paths: &StoragePaths) -> Result<(Vec<u8>, &'static str), StatusCode> {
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
    } else {
        inspect_image_file_header(&safe_path).map_err(|_| StatusCode::FORBIDDEN)?;
    }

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
        }
        let _ = fs::remove_dir_all(&tmp);
    }
}
