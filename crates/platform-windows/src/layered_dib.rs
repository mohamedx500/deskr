//! Persistent `CreateDIBSection` + `UpdateLayeredWindowIndirect` surface for CPU rasterization.

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC,
    SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ULW_ALPHA, UPDATELAYEREDWINDOWINFO, UpdateLayeredWindowIndirect,
};

/// Persistent 32bpp premultiplied BGRA DIB backing store for layered `HWND` updates.
pub struct LayeredDibSurface {
    mem_dc: HDC,
    dib: HBITMAP,
    bits_ptr: *mut u8,
    width: i32,
    height: i32,
}

impl LayeredDibSurface {
    /// Allocates a persistent `CreateDIBSection` sized `(width, height)`.
    pub fn create(width: i32, height: i32) -> Result<Self, PlatformError> {
        if width <= 0 || height <= 0 {
            return Err(PlatformError::OperationFailed(
                "LayeredDibSurface dimensions must be positive".into(),
            ));
        }
        let bmi = bgra_bitmap_info(width, height)?;
        // SAFETY: `CreateCompatibleDC(None)` creates a screen-compatible memory DC.
        let mem_dc = unsafe { CreateCompatibleDC(None) };
        if mem_dc.is_invalid() {
            return Err(PlatformError::OperationFailed(
                "CreateCompatibleDC failed".into(),
            ));
        }
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        // SAFETY: `bmi` describes a 32bpp top-down DIB and `bits_ptr` receives the pixel buffer.
        let dib = unsafe {
            CreateDIBSection(
                Some(mem_dc),
                &bmi,
                DIB_RGB_COLORS,
                &raw mut bits_ptr,
                None,
                0,
            )
        }
        .map_err(|e| {
            // SAFETY: `mem_dc` is valid and destroyed on `CreateDIBSection` failure.
            let _ = unsafe { DeleteDC(mem_dc) };
            PlatformError::OperationFailed(format!("CreateDIBSection failed: {e}"))
        })?;
        Ok(Self {
            mem_dc,
            dib,
            bits_ptr: bits_ptr.cast::<u8>(),
            width,
            height,
        })
    }

    /// Reallocates the DIB only when `(width, height)` changes.
    pub fn ensure_size(&mut self, width: i32, height: i32) -> Result<(), PlatformError> {
        if self.width == width && self.height == height {
            return Ok(());
        }
        *self = Self::create(width, height)?;
        Ok(())
    }

    /// Copies premultiplied RGBA pixels into the DIB and commits via `UpdateLayeredWindowIndirect`.
    pub fn present_premul_rgba(
        &mut self,
        hwnd: isize,
        x: i32,
        y: i32,
        rgba: &[u8],
        dirty: Option<(i32, i32, i32, i32)>,
    ) -> Result<(), PlatformError> {
        let expected = (self.width as usize) * (self.height as usize) * 4;
        if hwnd == 0 || rgba.len() < expected || self.bits_ptr.is_null() {
            return Err(PlatformError::OperationFailed(
                "invalid hwnd or RGBA source slice smaller than layered DIB surface".into(),
            ));
        }
        let dirty_rect = match clamp_dirty(dirty, self.width, self.height) {
            DirtyState::Full => None,
            DirtyState::Rect(r) => Some(r),
            DirtyState::Empty => return Ok(()),
        };
        copy_rgba_to_bgra(
            rgba,
            self.bits_ptr,
            self.width,
            self.height,
            dirty_rect.as_ref(),
        );
        commit_indirect(
            HWND(hwnd as *mut std::ffi::c_void),
            self.mem_dc,
            self.dib,
            (x, y),
            (self.width, self.height),
            dirty_rect.as_ref(),
        )
    }
}

impl Drop for LayeredDibSurface {
    fn drop(&mut self) {
        // SAFETY: `self.dib` and `self.mem_dc` are owned by `LayeredDibSurface`.
        unsafe {
            let _ = DeleteObject(self.dib.into());
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

fn bgra_bitmap_info(width: i32, height: i32) -> Result<BITMAPINFO, PlatformError> {
    let cb = u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>())
        .map_err(|e| PlatformError::OperationFailed(format!("BITMAPINFOHEADER size: {e}")))?;
    Ok(BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: cb,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    })
}

enum DirtyState {
    Full,
    Empty,
    Rect(RECT),
}

fn clamp_dirty(dirty: Option<(i32, i32, i32, i32)>, width: i32, height: i32) -> DirtyState {
    let Some((l, t, r, b)) = dirty else {
        return DirtyState::Full;
    };
    let left = l.clamp(0, width);
    let top = t.clamp(0, height);
    let right = r.clamp(left, width);
    let bottom = b.clamp(top, height);
    if right <= left || bottom <= top {
        return DirtyState::Empty;
    }
    DirtyState::Rect(RECT {
        left,
        top,
        right,
        bottom,
    })
}

fn copy_rgba_to_bgra(rgba: &[u8], dst_ptr: *mut u8, width: i32, height: i32, dirty: Option<&RECT>) {
    let w = width as usize;
    let total = w * (height as usize) * 4;
    // SAFETY: `dst_ptr` points to `width * height * 4` bytes owned by `CreateDIBSection`.
    let dst = unsafe { std::slice::from_raw_parts_mut(dst_ptr, total) };
    let (row_start, row_end, col_start, col_end) = match dirty {
        Some(r) => (
            r.top as usize,
            r.bottom as usize,
            r.left as usize,
            r.right as usize,
        ),
        None => (0, height as usize, 0, w),
    };
    for y in row_start..row_end {
        let row_off = y * w * 4;
        for x in col_start..col_end {
            let idx = row_off + x * 4;
            dst[idx] = rgba[idx + 2];
            dst[idx + 1] = rgba[idx + 1];
            dst[idx + 2] = rgba[idx];
            dst[idx + 3] = rgba[idx + 3];
        }
    }
}

fn commit_indirect(
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    pos: (i32, i32),
    size_px: (i32, i32),
    dirty: Option<&RECT>,
) -> Result<(), PlatformError> {
    // SAFETY: `mem_dc` and `dib` are valid GDI handles; `old` is restored after commit.
    let old = unsafe { SelectObject(mem_dc, dib.into()) };
    let pt_dst = POINT { x: pos.0, y: pos.1 };
    let size = SIZE {
        cx: size_px.0,
        cy: size_px.1,
    };
    let pt_src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: u8::try_from(AC_SRC_OVER).unwrap_or(0),
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: u8::try_from(AC_SRC_ALPHA).unwrap_or(1),
    };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: u32::try_from(std::mem::size_of::<UPDATELAYEREDWINDOWINFO>()).unwrap_or(80),
        hdcDst: HDC::default(),
        pptDst: &raw const pt_dst,
        psize: &raw const size,
        hdcSrc: mem_dc,
        pptSrc: &raw const pt_src,
        crKey: COLORREF(0),
        pblend: &raw const blend,
        dwFlags: ULW_ALPHA,
        prcDirty: dirty.map_or(std::ptr::null(), |r| &raw const *r),
    };
    // SAFETY: All pointers in `info` reference valid stack structs for this synchronous call.
    let res = unsafe { UpdateLayeredWindowIndirect(hwnd, &raw const info) };
    // SAFETY: Restores the original bitmap in `mem_dc`.
    let _ = unsafe { SelectObject(mem_dc, old) };
    if res.as_bool() {
        Ok(())
    } else {
        Err(PlatformError::OperationFailed(format!(
            "UpdateLayeredWindowIndirect failed: {}",
            windows::core::Error::from_thread()
        )))
    }
}
