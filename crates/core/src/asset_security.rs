//! Security validation for untrusted external assets: paths, symlinks, and image headers.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::config_reload::val_err;
use crate::error::CoreError;

/// Maximum permitted wallpaper/preview raster file size (`24 MiB` for 4K photos).
pub const MAX_IMAGE_FILE_BYTES: usize = 24 * 1024 * 1024;
/// Maximum permitted single image edge dimension (`8192` px).
pub const MAX_IMAGE_DIMENSION_PX: u32 = 8192;
/// Maximum permitted total image pixel area (`64 MP`).
pub const MAX_IMAGE_PIXELS: u64 = 64_000_000;

const MAX_HEADER_PROBE_BYTES: usize = 256 * 1024;

/// Supported raster image formats recognized by pre-decode header validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormatKind {
    /// Portable Network Graphics (`.png`).
    Png,
    /// JPEG / JFIF / Exif (`.jpg`, `.jpeg`).
    Jpeg,
    /// RIFF WebP (`.webp`, `VP8 `, `VP8L`, `VP8X`).
    Webp,
    /// Windows Bitmap (`.bmp`).
    Bmp,
    /// Graphics Interchange Format (`.gif`).
    Gif,
}

/// Dimensions and container format extracted safely from raw image header bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageHeaderInfo {
    /// Detected image format.
    pub format: ImageFormatKind,
    /// Decoded image width in pixels (`1..=8192`).
    pub width: u32,
    /// Decoded image height in pixels (`1..=8192`).
    pub height: u32,
}

/// Validates a relative asset/archive path against traversal, absolute prefixes, and Windows device names.
pub fn validate_safe_relative_path(name: &str) -> Result<(), CoreError> {
    if name.is_empty()
        || name.len() > 200
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains('\\')
        || name.contains(':')
        || name.bytes().any(|b| b < 0x20)
    {
        return Err(val_err(
            "asset.path",
            "unsafe or invalid relative asset path",
        ));
    }
    for seg in name.split('/') {
        validate_safe_segment(seg)?;
    }
    Ok(())
}

/// Validates a single asset identifier slug (`[a-zA-Z0-9_-]`, non-reserved, `<= 64` bytes).
pub fn validate_safe_asset_id(id: &str) -> Result<(), CoreError> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        || is_windows_reserved_name(id)
    {
        return Err(val_err("asset.id", "invalid or reserved asset identifier"));
    }
    Ok(())
}

fn validate_safe_segment(seg: &str) -> Result<(), CoreError> {
    if seg.is_empty()
        || seg == "."
        || seg == ".."
        || seg.ends_with('.')
        || seg.ends_with(' ')
        || is_windows_reserved_name(seg)
    {
        return Err(val_err(
            "asset.path",
            "rejected traversal, trailing dot/space, or Windows device name",
        ));
    }
    Ok(())
}

fn is_windows_reserved_name(seg: &str) -> bool {
    let stem = seg.split('.').next().unwrap_or(seg).trim_end();
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM0"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT0"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Resolves `rel` under `root`, rejecting symlinks/reparse points and any canonical escape outside `root`.
pub fn validate_contained_path(root: &Path, rel: &str) -> Result<PathBuf, CoreError> {
    validate_safe_relative_path(rel)?;
    let canon_root = fs::canonicalize(root)
        .map_err(|e| val_err("asset.root", &format!("unreadable root: {e}")))?;
    let mut cur = root.to_path_buf();
    let mut deepest_existing = canon_root.clone();
    for seg in rel.split('/') {
        cur.push(seg);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(val_err("asset.symlink", "symlink component rejected"));
            }
            let canon = fs::canonicalize(&cur)
                .map_err(|e| val_err("asset.path", &format!("canonicalize failed: {e}")))?;
            if !canon.starts_with(&canon_root) {
                return Err(val_err("asset.escape", "path escapes approved asset root"));
            }
            deepest_existing = canon;
        }
    }
    if !deepest_existing.starts_with(&canon_root) {
        return Err(val_err("asset.escape", "path escapes approved asset root"));
    }
    Ok(cur)
}

/// Pre-validates an image file on disk before decode: rejects symlinks, oversized files, and dimension bombs.
pub fn inspect_image_file_header(path: &Path) -> Result<ImageHeaderInfo, CoreError> {
    let meta = fs::symlink_metadata(path)
        .map_err(|e| val_err("image.io", &format!("stat image failed: {e}")))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(val_err("image.io", "image must be a regular non-symlink file"));
    }
    let file_len = usize::try_from(meta.len())
        .map_err(|_| val_err("image.size", "image file size overflow"))?;
    if file_len == 0 || file_len > MAX_IMAGE_FILE_BYTES {
        return Err(val_err(
            "image.size",
            "image file empty or exceeds 12 MiB limit",
        ));
    }
    let mut f = File::open(path)
        .map_err(|e| val_err("image.io", &format!("open image failed: {e}")))?;
    let probe_len = file_len.min(MAX_HEADER_PROBE_BYTES);
    let mut buf = vec![0u8; probe_len];
    f.read_exact(&mut buf)
        .map_err(|e| val_err("image.io", &format!("read image header failed: {e}")))?;
    match inspect_image_header(&buf) {
        Ok(info) => Ok(info),
        Err(_) if file_len > probe_len && buf.starts_with(&[0xFF, 0xD8]) => {
            let full = fs::read(path)
                .map_err(|e| val_err("image.io", &format!("read jpeg failed: {e}")))?;
            inspect_image_header(&full)
        }
        Err(err) => Err(err),
    }
}

/// Pre-validates raw image bytes and returns verified format and dimensions before decoding.
pub fn inspect_image_header(bytes: &[u8]) -> Result<ImageHeaderInfo, CoreError> {
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_FILE_BYTES {
        return Err(val_err("image.size", "image empty or exceeds 12 MiB limit"));
    }
    let info = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        parse_png_header(bytes)?
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        parse_webp_header(bytes)?
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        parse_jpeg_header(bytes)?
    } else if bytes.starts_with(b"BM") {
        parse_bmp_header(bytes)?
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        parse_gif_header(bytes)?
    } else {
        return Err(val_err(
            "image.format",
            "unsupported or malformed image header",
        ));
    };
    validate_dimensions(info)?;
    Ok(info)
}

fn validate_dimensions(info: ImageHeaderInfo) -> Result<(), CoreError> {
    let pixels = u64::from(info.width).saturating_mul(u64::from(info.height));
    if info.width == 0
        || info.height == 0
        || info.width > MAX_IMAGE_DIMENSION_PX
        || info.height > MAX_IMAGE_DIMENSION_PX
        || pixels > MAX_IMAGE_PIXELS
    {
        return Err(val_err(
            "image.dimensions",
            "image dimensions exceed 8192x8192 or 64 MP safety ceiling",
        ));
    }
    Ok(())
}

fn parse_png_header(bytes: &[u8]) -> Result<ImageHeaderInfo, CoreError> {
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return Err(val_err("image.png", "truncated or invalid PNG IHDR"));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Ok(ImageHeaderInfo {
        format: ImageFormatKind::Png,
        width,
        height,
    })
}

fn parse_webp_header(bytes: &[u8]) -> Result<ImageHeaderInfo, CoreError> {
    if bytes.len() < 30 {
        return Err(val_err("image.webp", "truncated WebP header"));
    }
    let chunk = &bytes[12..16];
    let (width, height) = match chunk {
        b"VP8X" => {
            let w = 1 + (u32::from(bytes[24])
                | (u32::from(bytes[25]) << 8)
                | (u32::from(bytes[26]) << 16));
            let h = 1 + (u32::from(bytes[27])
                | (u32::from(bytes[28]) << 8)
                | (u32::from(bytes[29]) << 16));
            (w, h)
        }
        b"VP8L" => {
            if bytes[20] != 0x2F {
                return Err(val_err("image.webp", "invalid VP8L signature"));
            }
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            (1 + (bits & 0x3FFF), 1 + ((bits >> 14) & 0x3FFF))
        }
        b"VP8 " => {
            if bytes[23..26] != [0x9D, 0x01, 0x2A] {
                return Err(val_err("image.webp", "invalid VP8 keyframe start code"));
            }
            let w = u32::from(u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3FFF);
            let h = u32::from(u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3FFF);
            (w, h)
        }
        _ => return Err(val_err("image.webp", "unsupported WebP chunk type")),
    };
    Ok(ImageHeaderInfo {
        format: ImageFormatKind::Webp,
        width,
        height,
    })
}

fn parse_jpeg_header(bytes: &[u8]) -> Result<ImageHeaderInfo, CoreError> {
    let mut i = 2usize;
    while i + 3 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if seg_len < 2 || i + seg_len > bytes.len() {
            return Err(val_err("image.jpeg", "corrupt JPEG segment length"));
        }
        if is_jpeg_sof_marker(marker) {
            if seg_len < 7 {
                return Err(val_err("image.jpeg", "truncated JPEG SOF segment"));
            }
            let height = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let width = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            return Ok(ImageHeaderInfo {
                format: ImageFormatKind::Jpeg,
                width,
                height,
            });
        }
        i += seg_len;
    }
    Err(val_err("image.jpeg", "JPEG SOF frame header not found"))
}

const fn is_jpeg_sof_marker(m: u8) -> bool {
    matches!(
        m,
        0xC0 | 0xC1
            | 0xC2
            | 0xC3
            | 0xC5
            | 0xC6
            | 0xC7
            | 0xC9
            | 0xCA
            | 0xCB
            | 0xCD
            | 0xCE
            | 0xCF
    )
}

fn parse_bmp_header(bytes: &[u8]) -> Result<ImageHeaderInfo, CoreError> {
    if bytes.len() < 26 {
        return Err(val_err("image.bmp", "truncated BMP header"));
    }
    let dib_size = u32::from_le_bytes([bytes[14], bytes[15], bytes[16], bytes[17]]);
    if dib_size < 40 {
        return Err(val_err("image.bmp", "unsupported BMP DIB header"));
    }
    let w_raw = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
    let h_raw = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
    if w_raw <= 0 || h_raw == 0 || h_raw == i32::MIN {
        return Err(val_err("image.bmp", "invalid BMP dimensions"));
    }
    Ok(ImageHeaderInfo {
        format: ImageFormatKind::Bmp,
        width: w_raw as u32,
        height: h_raw.unsigned_abs(),
    })
}

fn parse_gif_header(bytes: &[u8]) -> Result<ImageHeaderInfo, CoreError> {
    if bytes.len() < 10 {
        return Err(val_err("image.gif", "truncated GIF header"));
    }
    let width = u32::from(u16::from_le_bytes([bytes[6], bytes[7]]));
    let height = u32::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    Ok(ImageHeaderInfo {
        format: ImageFormatKind::Gif,
        width,
        height,
    })
}

#[cfg(test)]
#[path = "asset_security_tests.rs"]
mod tests;
