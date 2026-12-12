//! High-fidelity wallpaper staging and `JPEGImportQuality = 100` helper defeating Windows 85% JPEG blur.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use deskr_core::sha256::sha256_hex;
use deskr_platform::PlatformError;
use windows::Win32::Graphics::Imaging::IWICBitmapSource;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD, REG_VALUE_TYPE,
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::{Interface, w};

use crate::wic_preblur::{
    StaComGuard, convert_to_pbgra, copy_source_pixels, create_wic_factory, decode_first_frame,
    frame_size,
};
use crate::wic_preblur_io::write_high_quality_jpeg_atomic;

const MAX_STAGED_FILES: usize = 24;

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: Closes opened `HKCU` handle once.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

/// Reads `HKCU\Control Panel\Desktop\JPEGImportQuality`, returning `None` if absent.
#[must_use]
pub(crate) fn read_jpeg_import_quality() -> Option<u32> {
    let mut key = HKEY::default();
    // SAFETY: Opens user-mode `Control Panel\Desktop` read-only.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Control Panel\Desktop"),
            None,
            KEY_QUERY_VALUE,
            &raw mut key,
        )
    };
    if rc.is_err() {
        return None;
    }
    let _g = RegKeyGuard(key);
    let mut val = 0u32;
    let mut len = 4u32;
    let mut kind = REG_VALUE_TYPE(0);
    // SAFETY: Queries 4-byte DWORD value into stack `val`.
    let q = unsafe {
        RegQueryValueExW(
            key,
            w!("JPEGImportQuality"),
            None,
            Some(&raw mut kind),
            Some((&raw mut val).cast::<u8>()),
            Some(&raw mut len),
        )
    };
    (q.is_ok() && kind == REG_DWORD).then_some(val)
}

/// Sets `HKCU\Control Panel\Desktop\JPEGImportQuality` (or deletes it when `value` is `None`).
pub(crate) fn write_jpeg_import_quality(value: Option<u32>) {
    let mut key = HKEY::default();
    // SAFETY: Opens or creates user-mode `Control Panel\Desktop` with `KEY_SET_VALUE`.
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Control Panel\Desktop"),
            None,
            None,
            Default::default(),
            KEY_SET_VALUE,
            None,
            &raw mut key,
            None,
        )
    };
    if rc.is_err() {
        return;
    }
    let _g = RegKeyGuard(key);
    match value {
        Some(q) => {
            let bytes = q.clamp(60, 100).to_le_bytes();
            // SAFETY: Writes 4-byte DWORD `JPEGImportQuality` to per-user registry.
            let _ = unsafe {
                RegSetValueExW(key, w!("JPEGImportQuality"), None, REG_DWORD, Some(&bytes))
            };
        }
        None => {
            // SAFETY: Deletes previously absent `JPEGImportQuality` on clean journal restore.
            let _ = unsafe { RegDeleteValueW(key, w!("JPEGImportQuality")) };
        }
    }
}

/// Stages non-native wallpapers (e.g. `.webp`) as cached full-resolution 96%-quality `.jpg`
/// (~20x faster than 4K PNG zlib encoding and well under the 12 MiB preblur cap).
/// Native `.jpg`/`.jpeg`/`.png`/`.bmp` pass straight through because `JPEGImportQuality = 100` is active.
#[must_use]
pub(crate) fn stage_high_fidelity_wallpaper(image_path: &Path) -> PathBuf {
    let ext = image_path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp") {
        return image_path.to_path_buf();
    }
    let Some(stage_dir) = resolve_stage_dir() else {
        return image_path.to_path_buf();
    };
    let key = cache_key_for(image_path);
    let staged = stage_dir.join(format!("wp_{key}.jpg"));
    if staged.is_file() {
        return staged;
    }
    if decode_and_write_staged_jpeg(image_path, &staged).is_ok() {
        prune_old_staged_files(&stage_dir, &staged);
        staged
    } else {
        image_path.to_path_buf()
    }
}

fn decode_and_write_staged_jpeg(src: &Path, dst_jpg: &Path) -> Result<(), PlatformError> {
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory()?;
    let frame = decode_first_frame(&factory, src)?;
    let (w, h) = frame_size(&frame)?;
    let source: IWICBitmapSource = frame
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("WIC cast source: {e}")))?;
    let converted = convert_to_pbgra(&factory, &source)?;
    let pixels = copy_source_pixels(&converted, w, h)?;
    write_high_quality_jpeg_atomic(&factory, dst_jpg, w, h, &pixels)
}

fn resolve_stage_dir() -> Option<PathBuf> {
    let base = std::env::var_os("DESKR_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("deskr")))?;
    let dir = base.join("cache").join("wallpaper_stage");
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

fn cache_key_for(path: &Path) -> String {
    let meta = fs::metadata(path).ok();
    let len = meta.as_ref().map_or(0, fs::Metadata::len);
    let mtime = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let material = format!("{}|{}|{}", path.to_string_lossy(), len, mtime);
    let digest = sha256_hex(material.as_bytes());
    digest.chars().take(16).collect()
}

fn prune_old_staged_files(dir: &Path, keep: &Path) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<(u64, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p != keep)
        .map(|p| {
            let secs = fs::metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            (secs, p)
        })
        .collect();
    entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, stale) in entries.into_iter().skip(MAX_STAGED_FILES.saturating_sub(1)) {
        let _ = fs::remove_file(stale);
    }
}
