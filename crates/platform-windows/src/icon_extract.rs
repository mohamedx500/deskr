//! Windows shell icon and thumbnail extraction via `IShellItemImageFactory`.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use deskr_platform::{
    DecodedBitmap, IconProvider, IconRequest, IconRequestKind, IconSourceKey, PlatformError,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo, GetFileInformationByHandleEx,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoUninitialize, IPersistFile, STGM,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, IShellLinkW, SHCreateItemFromParsingName, SIIGBF, SIIGBF_CROPTOSQUARE,
    SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT, SIIGBF_SCALEUP, SIIGBF_THUMBNAILONLY, ShellLink,
};
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR};

const E_PENDING_HR: HRESULT = HRESULT(0x8000_000Au32 as i32);

/// RAII COM single-threaded apartment guard for worker threads and one-shot calls.
pub struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    /// Initializes COM STA on the current thread, failing if already initialized as MTA.
    pub fn init_sta() -> Result<Self, PlatformError> {
        let hr = {
            // SAFETY: `CoInitializeEx` initializes COM STA on the calling thread; balanced in `Drop`.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
        };
        if hr == RPC_E_CHANGED_MODE {
            return Err(PlatformError::OperationFailed(
                "COM thread already initialized with incompatible MTA mode".into(),
            ));
        }
        hr.ok()
            .map_err(|e| PlatformError::OperationFailed(format!("CoInitializeEx(STA): {e}")))?;
        Ok(Self {
            should_uninit: true,
        })
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Matches successful `CoInitializeEx` on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}

struct OwnedHbitmap(HBITMAP);

impl Drop for OwnedHbitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned GDI bitmap handle not selected into any DC.
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }
}

struct OwnedDc(HDC);

impl Drop for OwnedDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreateCompatibleDC` and has no selected custom objects.
            let _ = unsafe { DeleteDC(self.0) };
        }
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned Win32 file/directory handle.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Windows implementation of [`IconProvider`] backed by `IShellItemImageFactory`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsIconProvider;

impl IconProvider for WindowsIconProvider {
    fn resolve_source_key(&self, path: &Path) -> Result<IconSourceKey, PlatformError> {
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is null-terminated UTF-16; `dwDesiredAccess = 0` queries metadata without hydrating cloud stubs.
        let handle_res = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        };
        if let Ok(handle) = handle_res {
            let owned = OwnedHandle(handle);
            let mut info = FILE_ID_INFO::default();
            let size = u32::try_from(std::mem::size_of::<FILE_ID_INFO>())
                .map_err(|e| PlatformError::OperationFailed(format!("FILE_ID_INFO size: {e}")))?;
            // SAFETY: `owned.0` is a valid handle and `info` is a writable `FILE_ID_INFO`.
            let id_res = unsafe {
                GetFileInformationByHandleEx(owned.0, FileIdInfo, (&raw mut info).cast(), size)
            };
            if id_res.is_ok() {
                return Ok(IconSourceKey::FileId {
                    volume_serial: info.VolumeSerialNumber,
                    file_id: u128::from_le_bytes(info.FileId.Identifier),
                });
            }
        }
        Ok(IconSourceKey::Path(path.to_string_lossy().into_owned()))
    }

    fn extract_icon(&self, req: &IconRequest) -> Result<DecodedBitmap, PlatformError> {
        if req.path.as_os_str().is_empty() {
            return Err(PlatformError::OperationFailed(
                "icon request path must not be empty".into(),
            ));
        }
        if req.target_px == 0 || req.target_px > 1024 {
            return Err(PlatformError::OperationFailed(
                "target_px must be within 1..=1024".into(),
            ));
        }
        let _com = ComApartmentGuard::init_sta()?;
        let hpath = HSTRING::from(req.path.as_os_str());
        let factory: IShellItemImageFactory = {
            // SAFETY: `hpath` is a valid null-terminated HSTRING parsing path on an STA thread.
            unsafe { SHCreateItemFromParsingName(&hpath, None) }
        }
        .map_err(|e| {
            PlatformError::OperationFailed(format!(
                "SHCreateItemFromParsingName({}): {e}",
                req.path.display()
            ))
        })?;

        let edge = i32::try_from(req.target_px)
            .map_err(|_| PlatformError::OperationFailed("target_px overflow".into()))?;
        let size = SIZE { cx: edge, cy: edge };
        let (hbmp, is_thumbnail) = fetch_shell_bitmap(&factory, size, req)?;
        let bmp = extract_hbitmap_premul_bgra(hbmp.0, is_thumbnail)?;
        Ok(pad_nonsquare_thumbnail_to_square(bmp, req.target_px))
    }
}

fn fetch_shell_bitmap(
    factory: &IShellItemImageFactory,
    size: SIZE,
    req: &IconRequest,
) -> Result<(OwnedHbitmap, bool), PlatformError> {
    let thumb_flags = if req.crop_square {
        SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT | SIIGBF_CROPTOSQUARE
    } else {
        SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT
    };
    let icon_flags = SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT | SIIGBF_SCALEUP;
    match req.kind {
        IconRequestKind::ThumbnailOnly => Ok((get_image(factory, size, thumb_flags)?, true)),
        IconRequestKind::IconOnly => Ok((get_image(factory, size, icon_flags)?, false)),
        IconRequestKind::IconOrThumbnail => {
            if let Ok(hbmp) = get_image(factory, size, thumb_flags) {
                Ok((hbmp, true))
            } else {
                Ok((get_image(factory, size, icon_flags)?, false))
            }
        }
    }
}

fn get_image(
    factory: &IShellItemImageFactory,
    size: SIZE,
    flags: SIIGBF,
) -> Result<OwnedHbitmap, PlatformError> {
    let mut attempt = 0u32;
    loop {
        // SAFETY: `factory` is a valid COM `IShellItemImageFactory` on the current STA thread.
        match unsafe { factory.GetImage(size, flags) } {
            Ok(hbmp) => {
                if hbmp.is_invalid() {
                    return Err(PlatformError::OperationFailed(
                        "IShellItemImageFactory::GetImage returned null HBITMAP".into(),
                    ));
                }
                return Ok(OwnedHbitmap(hbmp));
            }
            Err(err) if err.code() == E_PENDING_HR && attempt < 15 => {
                attempt += 1;
                crate::desktop_window_state::pump_pending_messages();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(err) => {
                return Err(PlatformError::OperationFailed(format!(
                    "GetImage({flags:?}): {err}"
                )));
            }
        }
    }
}

fn extract_hbitmap_premul_bgra(
    hbmp: HBITMAP,
    is_thumbnail: bool,
) -> Result<DecodedBitmap, PlatformError> {
    let mut bmp = BITMAP::default();
    let bmp_size = i32::try_from(std::mem::size_of::<BITMAP>())
        .map_err(|e| PlatformError::OperationFailed(format!("BITMAP size: {e}")))?;
    // SAFETY: `hbmp` is a valid GDI `HBITMAP`; `bmp` receives `BITMAP` metadata.
    let got = unsafe { GetObjectW(hbmp.into(), bmp_size, Some((&raw mut bmp).cast())) };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight == 0 {
        return Err(PlatformError::OperationFailed(
            "GetObjectW(HBITMAP) failed or returned empty dimensions".into(),
        ));
    }
    let width = u32::try_from(bmp.bmWidth)
        .map_err(|_| PlatformError::OperationFailed("bitmap width negative".into()))?;
    let height = bmp.bmHeight.unsigned_abs();
    let byte_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| PlatformError::OperationFailed("bitmap buffer overflow".into()))?;

    // SAFETY: `CreateCompatibleDC(None)` creates a screen-compatible DC; `hbmp` stays unselected.
    let hdc = OwnedDc(unsafe { CreateCompatibleDC(None) });
    if hdc.0.is_invalid() {
        return Err(PlatformError::OperationFailed(
            "CreateCompatibleDC failed".into(),
        ));
    }
    let mut bmi = build_32bpp_topdown_bmi(bmp.bmWidth, height)?;
    let mut pixels = vec![0u8; byte_len];
    // SAFETY: `hbmp` is NOT selected into `hdc.0`; `pixels` holds `width * height * 4` bytes.
    let lines = unsafe {
        GetDIBits(
            hdc.0,
            hbmp,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut bmi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return Err(PlatformError::OperationFailed(
            "GetDIBits(32bpp top-down) failed".into(),
        ));
    }
    normalize_bgra_premul(&mut pixels);
    Ok(DecodedBitmap {
        width,
        height,
        pixels,
        is_thumbnail,
    })
}

fn pad_nonsquare_thumbnail_to_square(bmp: DecodedBitmap, target_px: u32) -> DecodedBitmap {
    if !bmp.is_thumbnail || bmp.width == bmp.height {
        return bmp;
    }
    let edge = target_px.max(bmp.width).max(bmp.height);
    if edge == 0 || edge > 1024 {
        return bmp;
    }
    let mut out = vec![0u8; (edge as usize) * (edge as usize) * 4];
    let ox = (edge - bmp.width) as usize / 2;
    let oy = (edge - bmp.height) as usize / 2;
    let row_bytes = (bmp.width as usize) * 4;
    let dst_stride = (edge as usize) * 4;
    for y in 0..(bmp.height as usize) {
        let src_off = y * row_bytes;
        let dst_off = (oy + y) * dst_stride + ox * 4;
        out[dst_off..dst_off + row_bytes]
            .copy_from_slice(&bmp.pixels[src_off..src_off + row_bytes]);
    }
    DecodedBitmap {
        width: edge,
        height: edge,
        pixels: out,
        is_thumbnail: true,
    }
}

fn build_32bpp_topdown_bmi(width: i32, height: u32) -> Result<BITMAPINFO, PlatformError> {
    Ok(BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>())
                .map_err(|e| PlatformError::OperationFailed(format!("BMI size: {e}")))?,
            biWidth: width,
            biHeight: -i32::try_from(height)
                .map_err(|_| PlatformError::OperationFailed("bitmap height overflow".into()))?,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    })
}

/// Normalizes Windows GDI/Shell 32bpp BGRA pixels into valid premultiplied BGRA8.
pub fn normalize_bgra_premul(pixels: &mut [u8]) {
    let mut any_nonzero_alpha = false;
    let mut any_nonzero_rgb = false;
    let mut any_exceeds_alpha = false;
    for px in pixels.as_chunks::<4>().0 {
        let (b, g, r, a) = (px[0], px[1], px[2], px[3]);
        if a != 0 {
            any_nonzero_alpha = true;
        }
        if b != 0 || g != 0 || r != 0 {
            any_nonzero_rgb = true;
        }
        if b > a || g > a || r > a {
            any_exceeds_alpha = true;
        }
    }
    if !any_nonzero_alpha && any_nonzero_rgb {
        for px in pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    } else if any_exceeds_alpha {
        for px in pixels.as_chunks_mut::<4>().0 {
            let a = u16::from(px[3]);
            px[0] = ((u16::from(px[0]) * a) / 255) as u8;
            px[1] = ((u16::from(px[1]) * a) / 255) as u8;
            px[2] = ((u16::from(px[2]) * a) / 255) as u8;
        }
    }
}

/// Creates a Windows `.lnk` shell shortcut at `lnk_path` pointing to `target`.
pub fn create_shell_shortcut(target: &Path, lnk_path: &Path) -> Result<(), PlatformError> {
    let _com = ComApartmentGuard::init_sta()?;
    // SAFETY: `ShellLink` is the standard in-proc shell shortcut coclass.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| PlatformError::OperationFailed(format!("CoCreateInstance(ShellLink): {e}")))?;
    let target_w = HSTRING::from(target.as_os_str());
    let lnk_w = HSTRING::from(lnk_path.as_os_str());
    // SAFETY: `target_w` is valid UTF-16; `IPersistFile::Save` writes the `.lnk` file cleanly.
    unsafe {
        link.SetPath(&target_w)
            .map_err(|e| PlatformError::OperationFailed(format!("IShellLinkW::SetPath: {e}")))?;
        let persist: IPersistFile = link
            .cast()
            .map_err(|e| PlatformError::OperationFailed(format!("cast IPersistFile: {e}")))?;
        persist
            .Save(&lnk_w, true)
            .map_err(|e| PlatformError::OperationFailed(format!("IPersistFile::Save: {e}")))?;
    }
    let _unused = STGM(0);
    Ok(())
}

#[cfg(test)]
#[path = "icon_extract_tests.rs"]
mod tests;
