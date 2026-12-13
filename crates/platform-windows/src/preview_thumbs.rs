//! Fast WIC image thumbnail and Win32 `.cur` / `.ani` / `.svg` cursor bitmap decoders for Control Center previews.

use std::fs;
use std::path::Path;

use deskr_core::{parse_svg_cursor, rasterize_svg_to_cur, validate_cursor_bytes};
use deskr_platform::{DecodedBitmap, PlatformError};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyCursor, DrawIconEx, HCURSOR, HICON, LoadCursorFromFileW,
};
use windows::core::{Interface, PCWSTR};

use crate::reg_hkcu::to_wide;
use crate::wic_preblur::{
    StaComGuard, convert_to_pbgra, copy_source_pixels, create_wic_factory, decode_first_frame,
    scale_source,
};

struct CursorHandleGuard(HCURSOR);
impl Drop for CursorHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was loaded via `LoadCursorFromFileW` and is owned by this guard.
            let _ = unsafe { DestroyCursor(self.0) };
        }
    }
}

struct DibDcGuard {
    dc: HDC,
    bmp: HBITMAP,
    old_obj: windows::Win32::Graphics::Gdi::HGDIOBJ,
}

impl Drop for DibDcGuard {
    fn drop(&mut self) {
        if !self.dc.is_invalid() && !self.old_obj.is_invalid() {
            // SAFETY: Restores the original GDI bitmap before deleting `bmp` and `dc`.
            let _ = unsafe { SelectObject(self.dc, self.old_obj) };
        }
        if !self.bmp.is_invalid() {
            // SAFETY: `self.bmp` is deselected and owned by this guard.
            let _ = unsafe { DeleteObject(self.bmp.into()) };
        }
        if !self.dc.is_invalid() {
            // SAFETY: `self.dc` was created by `CreateCompatibleDC`.
            let _ = unsafe { DeleteDC(self.dc) };
        }
    }
}

/// Decodes and downscales a local wallpaper image into a `target_w x target_h` premultiplied BGRA8 thumbnail.
pub fn decode_wallpaper_thumbnail(
    path: &Path,
    target_w: u32,
    target_h: u32,
) -> Result<DecodedBitmap, PlatformError> {
    let w = target_w.clamp(16, 640);
    let h = target_h.clamp(16, 400);
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory()?;
    let frame = decode_first_frame(&factory, path)?;
    let src: windows::Win32::Graphics::Imaging::IWICBitmapSource = frame
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("WIC cast source: {e}")))?;
    let scaled = scale_source(&factory, &src, w, h)?;
    let pbgra = convert_to_pbgra(&factory, &scaled)?;
    let pixels = copy_source_pixels(&pbgra, w, h)?;
    let bmp = DecodedBitmap {
        width: w,
        height: h,
        pixels,
        is_thumbnail: true,
    };
    if !bmp.is_valid_premultiplied() {
        return Err(PlatformError::OperationFailed(
            "decoded thumbnail failed premultiplied BGRA8 check".into(),
        ));
    }
    Ok(bmp)
}

/// Renders a `.cur`, `.ani`, or `.svg` cursor file into a `size_px x size_px` premultiplied BGRA8 preview bitmap.
pub fn decode_cursor_file_bitmap(
    path: &Path,
    size_px: u32,
) -> Result<DecodedBitmap, PlatformError> {
    let sz = size_px.clamp(24, 96);
    if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
    {
        return decode_svg_cursor_preview(path, sz as u16);
    }
    let raw = fs::read(path)
        .map_err(|e| PlatformError::OperationFailed(format!("read {}: {e}", path.display())))?;
    validate_cursor_bytes(&raw).map_err(|e| {
        PlatformError::OperationFailed(format!("invalid cursor {}: {e}", path.display()))
    })?;
    decode_win32_cursor_path(path, sz)
}

fn decode_svg_cursor_preview(path: &Path, sz: u16) -> Result<DecodedBitmap, PlatformError> {
    let svg_text = fs::read_to_string(path)
        .map_err(|e| PlatformError::OperationFailed(format!("read svg {}: {e}", path.display())))?;
    let parsed = parse_svg_cursor(&svg_text)
        .map_err(|e| PlatformError::OperationFailed(format!("parse svg: {e}")))?;
    let cur_bytes = rasterize_svg_to_cur(&parsed, &[sz], (0.125, 0.125))
        .map_err(|e| PlatformError::OperationFailed(format!("rasterize svg: {e}")))?;
    let tmp = std::env::temp_dir().join(format!("deskr_svg_prev_{}_{sz}.cur", std::process::id()));
    fs::write(&tmp, &cur_bytes)
        .map_err(|e| PlatformError::OperationFailed(format!("write temp cur: {e}")))?;
    let res = decode_win32_cursor_path(&tmp, u32::from(sz));
    let _ = fs::remove_file(&tmp);
    res
}

fn decode_win32_cursor_path(path: &Path, sz: u32) -> Result<DecodedBitmap, PlatformError> {
    let wide = to_wide(&path.to_string_lossy());
    // SAFETY: `wide` is a null-terminated UTF-16 path to a validated `.cur` / `.ani` file.
    let hcur = unsafe { LoadCursorFromFileW(PCWSTR(wide.as_ptr())) }
        .map_err(|e| PlatformError::OperationFailed(format!("LoadCursorFromFileW: {e}")))?;
    let _guard = CursorHandleGuard(hcur);
    let hicon = HICON(hcur.0);
    let on_black = render_cursor_onto_solid(hicon, sz, 0)?;
    let on_white = render_cursor_onto_solid(hicon, sz, 255)?;
    let pixels = reconstruct_premultiplied_cursor(&on_black, &on_white);
    Ok(DecodedBitmap {
        width: sz,
        height: sz,
        pixels,
        is_thumbnail: false,
    })
}

fn render_cursor_onto_solid(hicon: HICON, sz: u32, fill: u8) -> Result<Vec<u8>, PlatformError> {
    // SAFETY: Creates a memory DC compatible with the screen.
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        return Err(PlatformError::OperationFailed(
            "CreateCompatibleDC failed".into(),
        ));
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: sz as i32,
            biHeight: -(sz as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `bmi` specifies a valid top-down `sz x sz` 32-bpp DIB; `bits_ptr` receives the pixel buffer.
    let bmp = unsafe {
        CreateDIBSection(
            Some(dc),
            &raw const bmi,
            DIB_RGB_COLORS,
            &raw mut bits_ptr,
            None,
            0,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("CreateDIBSection: {e}")))?;
    if bmp.is_invalid() || bits_ptr.is_null() {
        // SAFETY: `dc` is valid and owned locally on error exit.
        let _ = unsafe { DeleteDC(dc) };
        return Err(PlatformError::OperationFailed(
            "CreateDIBSection null bits".into(),
        ));
    }
    // SAFETY: Selects `bmp` into `dc` and stores previous object for `DibDcGuard` restoration.
    let old_obj = unsafe { SelectObject(dc, bmp.into()) };
    let _dib_guard = DibDcGuard { dc, bmp, old_obj };

    let byte_len = (sz as usize) * (sz as usize) * 4;
    // SAFETY: `bits_ptr` points to `byte_len` writable DIB bytes owned for `_dib_guard`'s lifetime.
    let slice = unsafe { std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), byte_len) };
    for px in slice.as_chunks_mut::<4>().0 {
        *px = [fill, fill, fill, 255];
    }
    // SAFETY: `dc` has `bmp` selected and `hicon` is a valid loaded cursor handle.
    let _ = unsafe { DrawIconEx(dc, 0, 0, hicon, sz as i32, sz as i32, 0, None, DI_NORMAL) };
    // SAFETY: Ensures GDI raster operations into the DIB section have completed before reading `slice`.
    let _ = unsafe { GdiFlush() };
    Ok(slice.to_vec())
}

fn reconstruct_premultiplied_cursor(on_black: &[u8], on_white: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; on_black.len()];
    for ((blk, wht), dst) in on_black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(on_white.as_chunks::<4>().0.iter())
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let diff_b = i16::from(wht[0]) - i16::from(blk[0]);
        let diff_g = i16::from(wht[1]) - i16::from(blk[1]);
        let diff_r = i16::from(wht[2]) - i16::from(blk[2]);
        if diff_b < -32 && diff_g < -32 && diff_r < -32 {
            // 1-bit XOR-inverted interior pixel: render crisp high-contrast icy highlight.
            dst[0] = 235;
            dst[1] = 228;
            dst[2] = 215;
            dst[3] = 240;
        } else {
            let min_diff = diff_b.min(diff_g).min(diff_r).clamp(0, 255);
            let alpha = (255 - min_diff) as u8;
            dst[0] = blk[0].min(alpha);
            dst[1] = blk[1].min(alpha);
            dst[2] = blk[2].min(alpha);
            dst[3] = alpha;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::resolve_bundled_assets_dir;

    fn write_test_bmp(path: &Path) {
        let (w, h): (u32, u32) = (32, 20);
        let file_size = 54 + w * h * 3;
        let mut buf = Vec::with_capacity(file_size as usize);
        buf.extend_from_slice(b"BM");
        buf.extend_from_slice(&file_size.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&54u32.to_le_bytes());
        buf.extend_from_slice(&40u32.to_le_bytes());
        buf.extend_from_slice(&w.to_le_bytes());
        buf.extend_from_slice(&h.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&24u16.to_le_bytes());
        buf.extend_from_slice(&[0u8; 24]);
        for _ in 0..(w * h) {
            buf.extend_from_slice(&[110, 64, 30]);
        }
        std::fs::write(path, buf).expect("write test bmp");
    }

    fn is_missing_webp_codec_err(err: &PlatformError) -> bool {
        let msg = err.to_string();
        msg.contains("0x88982F8B") || msg.contains("0x88982F50")
    }

    #[test]
    fn decodes_bundled_webp_wallpapers_and_external_cursors_to_valid_premultiplied_bgra() {
        let bmp = std::env::temp_dir().join(format!("deskr_wic_thumb_{}.bmp", std::process::id()));
        write_test_bmp(&bmp);
        let native_wp = decode_wallpaper_thumbnail(&bmp, 160, 100).expect("native WIC BMP");
        let _ = std::fs::remove_file(&bmp);
        assert_eq!((native_wp.width, native_wp.height), (160, 100));
        assert!(native_wp.is_valid_premultiplied());

        let assets = resolve_bundled_assets_dir().expect("bundled assets");
        for rel in [
            "wallpapers/abyfjorden_milky_way.webp",
            "wallpapers/thumbs/abyfjorden_milky_way.webp",
        ] {
            match decode_wallpaper_thumbnail(&assets.join(rel), 160, 100) {
                Ok(wp) => {
                    assert_eq!((wp.width, wp.height), (160, 100));
                    assert!(wp.is_valid_premultiplied());
                }
                // Windows Server CI runners omit the optional Microsoft Store WebP WIC codec.
                Err(err) if is_missing_webp_codec_err(&err) => {}
                Err(err) => panic!("{rel}: {err}"),
            }
        }

        for rel in [
            "cursors/bibata_modern_classic/arrow.cur",
            "cursors/bibata_modern_classic/wait.ani",
            "cursors/bibata_modern_ice/arrow.cur",
            "cursors/aero_modern_dark/arrow.cur",
            "cursors/modern_inverted/arrow.cur",
            "cursors/mini_compact/arrow.cur",
        ] {
            let cur = decode_cursor_file_bitmap(&assets.join(rel), 48).expect(rel);
            assert_eq!((cur.width, cur.height), (48, 48));
            assert!(cur.is_valid_premultiplied());
            assert!(
                cur.pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
                "{rel} had all-zero alpha"
            );
        }

        let bad_img =
            std::env::temp_dir().join(format!("deskr_bad_wic_{}.webp", std::process::id()));
        fs::write(&bad_img, b"RIFF\x00\x00\x00\x00WEBPGARBAGE").expect("write bad");
        assert!(decode_wallpaper_thumbnail(&bad_img, 160, 100).is_err());
        let _ = fs::remove_file(&bad_img);
    }
}
