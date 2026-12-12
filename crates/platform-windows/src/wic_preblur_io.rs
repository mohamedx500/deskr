//! WIC PNG encoding and premultiplied BGRA canvas composition helpers.

use std::fs;
use std::path::{Path, PathBuf};

use deskr_core::RectI32;
use deskr_core::preblur::PreblurCropPlan;
use deskr_platform::PlatformError;
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::StructuredStorage::PROPBAG2;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{HSTRING, PCWSTR, PWSTR};

pub(crate) fn write_png_atomic(
    factory: &IWICImagingFactory,
    out_path: &Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), PlatformError> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PlatformError::OperationFailed(format!("create cache dir: {e}")))?;
    }
    let tmp_path = temp_png_path(out_path);
    encode_png_file(factory, &tmp_path, width, height, pixels)?;
    if let Err(err) = fs::rename(&tmp_path, out_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(PlatformError::OperationFailed(format!(
            "rename {} -> {}: {err}",
            tmp_path.display(),
            out_path.display()
        )));
    }
    Ok(())
}

pub(crate) fn encode_png_file(
    factory: &IWICImagingFactory,
    path: &Path,
    width: u32,
    height: u32,
    pixels: &[u8],
) -> Result<(), PlatformError> {
    let path_h = HSTRING::from(path.as_os_str());
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| PlatformError::OperationFailed("PNG stride overflow".into()))?;
    // SAFETY: Creates and opens `path_h` for WIC PNG encoding.
    let stream = unsafe { factory.CreateStream() }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CreateStream: {e}")))?;
    // SAFETY: `path_h` is valid UTF-16; `GENERIC_WRITE` opens file exclusively for writing.
    unsafe { stream.InitializeFromFilename(PCWSTR(path_h.as_ptr()), GENERIC_WRITE.0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC stream init: {e}")))?;
    let png_guid = GUID_ContainerFormatPng;
    // SAFETY: Instantiates the WIC PNG encoder.
    let encoder = unsafe { factory.CreateEncoder(&raw const png_guid, std::ptr::null()) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CreateEncoder(PNG): {e}")))?;
    // SAFETY: Binds `encoder` to `stream`.
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }.map_err(|e| {
        PlatformError::OperationFailed(format!("IWICBitmapEncoder::Initialize: {e}"))
    })?;
    let mut frame_opt = None;
    let mut bag_opt = None;
    // SAFETY: Creates frame 0 in the PNG encoder.
    unsafe { encoder.CreateNewFrame(&raw mut frame_opt, &raw mut bag_opt) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CreateNewFrame: {e}")))?;
    let frame = frame_opt
        .ok_or_else(|| PlatformError::OperationFailed("WIC CreateNewFrame returned None".into()))?;
    let commit_res: windows::core::Result<()> = (|| {
        // SAFETY: Initializes PNG frame and writes `32bppPBGRA` pixel buffer.
        unsafe {
            frame.Initialize(bag_opt.as_ref())?;
            frame.SetSize(width, height)?;
            let mut fmt = GUID_WICPixelFormat32bppPBGRA;
            frame.SetPixelFormat(&raw mut fmt)?;
            frame.WritePixels(height, stride, pixels)?;
            frame.Commit()?;
            encoder.Commit()
        }
    })();
    commit_res
        .map_err(|e| PlatformError::OperationFailed(format!("WIC PNG encode commit: {e}")))?;
    Ok(())
}

/// Atomically encodes a crisp high-quality JPEG (`ImageQuality = 0.96`, ~20x faster than 4K PNG
/// and safely under the 12 MiB preblur image validation cap).
pub(crate) fn write_high_quality_jpeg_atomic(
    factory: &IWICImagingFactory,
    out_path: &Path,
    width: u32,
    height: u32,
    pbgra_pixels: &[u8],
) -> Result<(), PlatformError> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PlatformError::OperationFailed(format!("create cache dir: {e}")))?;
    }
    let tmp_path = temp_png_path(out_path);
    encode_jpeg_file(factory, &tmp_path, width, height, pbgra_pixels)?;
    if let Err(err) = fs::rename(&tmp_path, out_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(PlatformError::OperationFailed(format!(
            "rename {} -> {}: {err}",
            tmp_path.display(),
            out_path.display()
        )));
    }
    Ok(())
}

fn encode_jpeg_file(
    factory: &IWICImagingFactory,
    path: &Path,
    width: u32,
    height: u32,
    pbgra_pixels: &[u8],
) -> Result<(), PlatformError> {
    let bgr = pbgra_to_bgr24(pbgra_pixels);
    let stride = width
        .checked_mul(3)
        .ok_or_else(|| PlatformError::OperationFailed("JPEG stride overflow".into()))?;
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: Creates and opens `path_h` for WIC JPEG encoding.
    let stream = unsafe { factory.CreateStream() }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CreateStream: {e}")))?;
    // SAFETY: `path_h` is valid UTF-16; `GENERIC_WRITE` opens file exclusively for writing.
    unsafe { stream.InitializeFromFilename(PCWSTR(path_h.as_ptr()), GENERIC_WRITE.0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC stream init: {e}")))?;
    let jpg_guid = GUID_ContainerFormatJpeg;
    // SAFETY: Instantiates the WIC JPEG encoder.
    let encoder = unsafe { factory.CreateEncoder(&raw const jpg_guid, std::ptr::null()) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CreateEncoder(JPEG): {e}")))?;
    // SAFETY: Binds `encoder` to `stream`.
    unsafe { encoder.Initialize(&stream, WICBitmapEncoderNoCache) }.map_err(|e| {
        PlatformError::OperationFailed(format!("IWICBitmapEncoder::Initialize: {e}"))
    })?;
    let mut frame_opt = None;
    let mut bag_opt = None;
    // SAFETY: Creates frame 0 and encoder property bag for `ImageQuality`.
    unsafe { encoder.CreateNewFrame(&raw mut frame_opt, &raw mut bag_opt) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CreateNewFrame: {e}")))?;
    let frame = frame_opt
        .ok_or_else(|| PlatformError::OperationFailed("WIC CreateNewFrame returned None".into()))?;
    if let Some(ref bag) = bag_opt {
        let mut prop_name: Vec<u16> = "ImageQuality"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let prop = PROPBAG2 {
            pstrName: PWSTR(prop_name.as_mut_ptr()),
            ..Default::default()
        };
        let val = VARIANT::from(0.96f32);
        // SAFETY: Configures WIC JPEG `ImageQuality = 0.96` on valid `IPropertyBag2`.
        let _ = unsafe { bag.Write(1, &raw const prop, &raw const val) };
    }
    let commit_res: windows::core::Result<()> = (|| {
        // SAFETY: Initializes JPEG frame and writes `24bppBGR` pixel buffer.
        unsafe {
            frame.Initialize(bag_opt.as_ref())?;
            frame.SetSize(width, height)?;
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&raw mut fmt)?;
            frame.WritePixels(height, stride, &bgr)?;
            frame.Commit()?;
            encoder.Commit()
        }
    })();
    commit_res.map_err(|e| PlatformError::OperationFailed(format!("WIC JPEG encode commit: {e}")))
}

fn pbgra_to_bgr24(pbgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity((pbgra.len() / 4) * 3);
    for px in pbgra.as_chunks::<4>().0 {
        out.push(px[0]);
        out.push(px[1]);
        out.push(px[2]);
    }
    out
}

fn temp_png_path(out_path: &Path) -> PathBuf {
    let mut name = out_path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "preblur.png".to_owned());
    name.push_str(&format!(".{}.tmp", std::process::id()));
    out_path.with_file_name(name)
}

pub(crate) fn solid_bgra_canvas(width: u32, height: u32, rgb: u32) -> Vec<u8> {
    let r = ((rgb >> 16) & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = (rgb & 0xFF) as u8;
    let px = [b, g, r, 255u8];
    let count = (width as usize).saturating_mul(height as usize);
    let mut buf = Vec::with_capacity(count.saturating_mul(4));
    for _ in 0..count {
        buf.extend_from_slice(&px);
    }
    buf
}

pub(crate) fn blit_patch_onto_canvas(
    canvas: &mut [u8],
    canvas_w: u32,
    canvas_h: u32,
    patch: &[u8],
    dest: RectI32,
) {
    let pw = dest.width.max(0) as usize;
    let ph = dest.height.max(0) as usize;
    let cw = canvas_w as usize;
    let ch = canvas_h as usize;
    for y in 0..ph {
        let dy = dest.y + (y as i32);
        if dy < 0 || (dy as usize) >= ch {
            continue;
        }
        let dx = dest.x.max(0) as usize;
        let copy_cols = pw.min(cw.saturating_sub(dx));
        let src_off = y * pw * 4;
        let dst_off = ((dy as usize) * cw + dx) * 4;
        let bytes = copy_cols * 4;
        if src_off + bytes <= patch.len() && dst_off + bytes <= canvas.len() {
            canvas[dst_off..dst_off + bytes].copy_from_slice(&patch[src_off..src_off + bytes]);
        }
    }
}

pub(crate) fn tile_patch_onto_canvas(canvas: &mut [u8], patch: &[u8], plan: &PreblurCropPlan) {
    let tw = plan.tile_patch_px.0.max(1) as usize;
    let th = plan.tile_patch_px.1.max(1) as usize;
    let cw = plan.canvas_w as usize;
    let x0 = plan.dest_paste_px.x.max(0) as usize;
    let y0 = plan.dest_paste_px.y.max(0) as usize;
    let x1 = plan
        .dest_paste_px
        .x
        .saturating_add(plan.dest_paste_px.width)
        .clamp(0, plan.canvas_w as i32) as usize;
    let y1 = plan
        .dest_paste_px
        .y
        .saturating_add(plan.dest_paste_px.height)
        .clamp(0, plan.canvas_h as i32) as usize;
    let ph_x = plan.tile_phase_px.0.rem_euclid(tw as i32) as usize;
    let ph_y = plan.tile_phase_px.1.rem_euclid(th as i32) as usize;
    for y in y0..y1 {
        let py = ((y - y0) + ph_y) % th;
        for x in x0..x1 {
            let px = ((x - x0) + ph_x) % tw;
            let s = (py * tw + px) * 4;
            let d = (y * cw + x) * 4;
            if s + 4 <= patch.len() && d + 4 <= canvas.len() {
                canvas[d..d + 4].copy_from_slice(&patch[s..s + 4]);
            }
        }
    }
}
