//! Shell `SHCreateDataObject` builder and `IDragSourceHelper` floating drag-ghost bitmap renderer.

use std::path::{Path, PathBuf};

use deskr_platform::{DecodedBitmap, DragOutOutcome, IconProvider, IconRequest, IconRequestKind};
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateDIBSection, DIB_RGB_COLORS, DeleteObject, HBITMAP,
    HGDIOBJ,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper, IDragSourceHelper2,
    ILFindLastID, ILFree, SHCreateDataObject, SHDRAGIMAGE, SHParseDisplayName,
};
use windows_core::{HSTRING, Interface};

use crate::icon_extract::WindowsIconProvider;

const DRAG_IMG_W: i32 = 84;
const DRAG_IMG_H: i32 = 84;
const ICON_SIZE: i32 = 48;

/// Detailed outcome of a synchronous Windows Shell OLE `DoDragDrop` session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileDragResult {
    /// Standard OLE drop outcome (`Completed(effect)` or `Cancelled`).
    pub outcome: DragOutOutcome,
    /// `true` when cancelled specifically via the `Escape` key (never treat as a desktop drop).
    pub escaped: bool,
    /// Physical virtual-screen cursor coordinates when `DoDragDrop` returned.
    pub end_screen_px: Option<(i32, i32)>,
    /// `true` when `end_screen_px` lies directly over uncovered native Windows Desktop.
    pub ended_over_native_desktop: bool,
}

pub(crate) struct ShellPidl(pub(crate) *mut ITEMIDLIST);

impl Drop for ShellPidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by `SHParseDisplayName` and is freed once here.
            unsafe { ILFree(Some(self.0)) };
        }
    }
}

/// Creates a genuine Windows Shell `IDataObject` via `SHCreateDataObject` when all `paths` exist
/// and share a single parent folder (returning `None` for multi-folder selections or virtual paths).
pub(crate) fn try_create_shell_data_object(paths: &[PathBuf]) -> Option<IDataObject> {
    let first_parent = paths.first()?.parent()?;
    if first_parent.as_os_str().is_empty() {
        return None;
    }
    let parent_norm = first_parent.to_string_lossy().to_ascii_lowercase();
    if !paths.iter().all(|p| {
        p.exists()
            && p.parent()
                .is_some_and(|par| par.to_string_lossy().to_ascii_lowercase() == parent_norm)
    }) {
        return None;
    }
    let parent_pidl = parse_pidl(first_parent)?;
    let mut item_pidls = Vec::with_capacity(paths.len());
    for p in paths {
        item_pidls.push(parse_pidl(p)?);
    }
    let child_ptrs: Vec<*const ITEMIDLIST> = item_pidls
        .iter()
        .map(|p| {
            // SAFETY: `p.0` is a non-null absolute PIDL kept alive by `item_pidls` across `SHCreateDataObject`.
            unsafe { ILFindLastID(p.0) }.cast_const()
        })
        .collect();
    if child_ptrs.iter().any(|p| p.is_null()) {
        return None;
    }
    // SAFETY: `parent_pidl` and `item_pidls` remain valid for the synchronous `SHCreateDataObject` call.
    unsafe { SHCreateDataObject(Some(parent_pidl.0), Some(&child_ptrs), None::<&IDataObject>) }.ok()
}

pub(crate) fn parse_pidl_err(path: &Path) -> Result<ShellPidl, deskr_platform::PlatformError> {
    let wide = HSTRING::from(path.as_os_str());
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `wide` is valid UTF-16 and `pidl` receives the allocated `ITEMIDLIST`.
    unsafe { SHParseDisplayName(&wide, None, &raw mut pidl, 0, None) }.map_err(|e| {
        deskr_platform::PlatformError::OperationFailed(format!("SHParseDisplayName: {e}"))
    })?;
    if pidl.is_null() {
        return Err(deskr_platform::PlatformError::OperationFailed(
            "SHParseDisplayName returned null PIDL".into(),
        ));
    }
    Ok(ShellPidl(pidl))
}

fn parse_pidl(path: &Path) -> Option<ShellPidl> {
    parse_pidl_err(path).ok()
}

/// Attaches a native DWM/Shell floating drag image (icon + multi-item count badge) to `data_obj`
/// via `IDragSourceHelper::InitializeFromBitmap` so the drag ghost floats cleanly above all apps.
pub(crate) fn attach_shell_drag_image(data_obj: &IDataObject, paths: &[PathBuf]) {
    let Some(first) = paths.first() else {
        return;
    };
    let Ok(helper) =
        // SAFETY: Standard in-proc Shell `CLSID_DragDropHelper` COM instance on STA UI thread.
        (unsafe { CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) })
    else {
        return;
    };
    if let Ok(helper2) = helper.cast::<IDragSourceHelper2>() {
        // SAFETY: Enables native Shell drop-description tooltips ("Open with...", "Copy to...").
        let _ = unsafe { helper2.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32) };
    }
    let icon = extract_primary_icon(first);
    let Some(hbmp) = create_drag_image_hbitmap(icon.as_ref(), paths.len()) else {
        return;
    };
    let shdi = SHDRAGIMAGE {
        sizeDragImage: SIZE {
            cx: DRAG_IMG_W,
            cy: DRAG_IMG_H,
        },
        ptOffset: POINT {
            x: DRAG_IMG_W / 2,
            y: DRAG_IMG_H / 2,
        },
        hbmpDragImage: hbmp,
        crColorKey: COLORREF(0xFFFF_FFFF),
    };
    // SAFETY: Transfers `hbmp` ownership to Shell on success; on error we delete `hbmp` below.
    if unsafe { helper.InitializeFromBitmap(&shdi, data_obj) }.is_err() {
        // SAFETY: `hbmp` was not adopted by `IDragSourceHelper` and must be freed to avoid GDI leaks.
        let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
    }
}

fn extract_primary_icon(path: &Path) -> Option<DecodedBitmap> {
    let req = IconRequest {
        path: path.to_path_buf(),
        source_hint: None,
        target_px: ICON_SIZE as u32,
        kind: IconRequestKind::IconOrThumbnail,
        crop_square: false,
    };
    WindowsIconProvider.extract_icon(&req).ok()
}

fn create_drag_image_hbitmap(icon: Option<&DecodedBitmap>, count: usize) -> Option<HBITMAP> {
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(std::mem::size_of::<BITMAPINFOHEADER>()).unwrap_or(40),
            biWidth: DRAG_IMG_W,
            biHeight: -DRAG_IMG_H,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let hbmp = {
        // SAFETY: Creates a top-down 32bpp premultiplied BGRA DIB section; `bits` receives pixel memory.
        unsafe { CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &raw mut bits, None, 0) }
    }
    .ok()?;
    if bits.is_null() {
        // SAFETY: Frees invalid DIB section on null pixel buffer.
        let _ = unsafe { DeleteObject(HGDIOBJ(hbmp.0)) };
        return None;
    }
    let pixel_count = (DRAG_IMG_W * DRAG_IMG_H) as usize;
    // SAFETY: `bits` points to `DRAG_IMG_W * DRAG_IMG_H * 4` writable bytes inside the live DIB.
    let buf = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), pixel_count * 4) };
    paint_drag_bitmap(buf, DRAG_IMG_W as usize, DRAG_IMG_H as usize, icon, count);
    Some(hbmp)
}

fn paint_drag_bitmap(
    buf: &mut [u8],
    w: usize,
    h: usize,
    icon: Option<&DecodedBitmap>,
    count: usize,
) {
    buf.fill(0);
    draw_rounded_card(buf, (w, h), (8, 8, w - 16, h - 16), 10, [26, 22, 18, 176]);
    if let Some(bmp) = icon {
        blit_centered_icon(buf, w, h, bmp);
    } else {
        draw_rounded_card(buf, (w, h), (24, 24, 36, 36), 6, [212, 120, 0, 210]);
    }
    if count > 1 {
        draw_count_badge(buf, w, h, count);
    }
}

fn blit_centered_icon(dst: &mut [u8], dst_w: usize, dst_h: usize, bmp: &DecodedBitmap) {
    let bw = bmp.width as usize;
    let bh = bmp.height as usize;
    if bw == 0 || bh == 0 {
        return;
    }
    let ox = dst_w.saturating_sub(bw) / 2;
    let oy = dst_h.saturating_sub(bh) / 2;
    for y in 0..bh.min(dst_h.saturating_sub(oy)) {
        for x in 0..bw.min(dst_w.saturating_sub(ox)) {
            let si = (y * bw + x) * 4;
            if si + 3 >= bmp.pixels.len() {
                continue;
            }
            let src = [
                bmp.pixels[si],
                bmp.pixels[si + 1],
                bmp.pixels[si + 2],
                bmp.pixels[si + 3],
            ];
            blend_premul_pixel(dst, dst_w, ox + x, oy + y, src);
        }
    }
}

fn draw_rounded_card(
    buf: &mut [u8],
    dims: (usize, usize),
    rect: (usize, usize, usize, usize),
    rad: i32,
    bgra: [u8; 4],
) {
    let (w, h) = dims;
    let (x0, y0, cw, ch) = rect;
    let premul = premul_bgra(bgra);
    let r2 = rad * rad;
    for y in y0..(y0 + ch).min(h) {
        for x in x0..(x0 + cw).min(w) {
            let lx = (x - x0) as i32;
            let ly = (y - y0) as i32;
            let dx = if lx < rad {
                rad - lx
            } else if lx >= cw as i32 - rad {
                lx - (cw as i32 - rad - 1)
            } else {
                0
            };
            let dy = if ly < rad {
                rad - ly
            } else if ly >= ch as i32 - rad {
                ly - (ch as i32 - rad - 1)
            } else {
                0
            };
            if dx * dx + dy * dy <= r2 {
                blend_premul_pixel(buf, w, x, y, premul);
            }
        }
    }
}

fn draw_count_badge(buf: &mut [u8], w: usize, h: usize, count: usize) {
    let text = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let text_w = text.len() * 6 - 1;
    let bw = (text_w + 10).max(20);
    let bh = 18usize;
    let bx = w.saturating_sub(bw + 2);
    let by = 2usize;
    draw_rounded_card(buf, (w, h), (bx, by, bw, bh), 9, [212, 120, 0, 245]);
    let start_x = bx + (bw.saturating_sub(text_w)) / 2;
    let start_y = by + (bh.saturating_sub(7)) / 2;
    for (ci, ch) in text.chars().enumerate() {
        let glyph = glyph_5x7(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5usize {
                if (bits & (1 << (4 - col))) != 0 {
                    blend_premul_pixel(buf, w, start_x + ci * 6 + col, start_y + row, [255; 4]);
                }
            }
        }
    }
}

fn premul_bgra(bgra: [u8; 4]) -> [u8; 4] {
    let a = u16::from(bgra[3]);
    [
        ((u16::from(bgra[0]) * a + 127) / 255) as u8,
        ((u16::from(bgra[1]) * a + 127) / 255) as u8,
        ((u16::from(bgra[2]) * a + 127) / 255) as u8,
        bgra[3],
    ]
}

fn blend_premul_pixel(buf: &mut [u8], w: usize, x: usize, y: usize, src: [u8; 4]) {
    let di = (y * w + x) * 4;
    if di + 3 >= buf.len() {
        return;
    }
    let inv_a = 255u16 - u16::from(src[3]);
    for c in 0..4 {
        let out = u16::from(src[c]) + ((u16::from(buf[di + c]) * inv_a + 127) / 255);
        buf[di + c] = out.min(255) as u8;
    }
}

const fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        _ => [0; 7],
    }
}
