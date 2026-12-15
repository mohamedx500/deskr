//! WIC (`Win32_Graphics_Imaging`) decode, crop/scale, 3-pass pure-Rust blur, and atomic PNG cache codec.

use std::path::Path;

use deskr_core::RectI32;
use deskr_core::preblur::{PreblurCropPlan, blur_premul_bgra8, map_box_to_wallpaper_crop};
use deskr_platform::{DecodedBitmap, PlatformError, PreblurCodec, PreblurJobSpec};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapClipper,
    IWICBitmapFrameDecode, IWICBitmapScaler, IWICBitmapSource, IWICFormatConverter,
    IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::core::{HSTRING, Interface, PCWSTR};

use crate::wic_preblur_io::{
    blit_patch_onto_canvas, solid_bgra_canvas, tile_patch_onto_canvas, write_png_atomic,
};

/// Windows Imaging Component (`IWICImagingFactory`) wallpaper pre-blur codec.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsPreblurCodec;

pub(crate) struct StaComGuard {
    should_uninit: bool,
}

impl StaComGuard {
    pub(crate) fn ensure_sta() -> Self {
        // SAFETY: Initializes COM STA when the calling thread has no active COM apartment.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for StaComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balances the successful `CoInitializeEx` call on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Saves a premultiplied `BGRA8` buffer (`width * height * 4` bytes) atomically as a PNG file.
pub fn save_premul_bgra8_png(
    out_png_path: &Path,
    width: u32,
    height: u32,
    premul_bgra: &[u8],
) -> Result<(), PlatformError> {
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory()?;
    write_png_atomic(&factory, out_png_path, width, height, premul_bgra)
}

impl PreblurCodec for WindowsPreblurCodec {
    fn build_blurred_cache_png(&self, spec: &PreblurJobSpec) -> Result<(), PlatformError> {
        let _com = StaComGuard::ensure_sta();
        let factory = create_wic_factory()?;
        let frame = decode_first_frame(&factory, &spec.wallpaper_path)?;
        let (img_w, img_h) = frame_size(&frame)?;
        let plan = map_box_to_wallpaper_crop(
            img_w,
            img_h,
            spec.monitor_bounds_px,
            spec.target_rect_px,
            spec.position,
            spec.blur_radius_px,
            spec.max_edge_px,
        );
        let mut canvas = build_canvas_bgra(&factory, &frame, &plan, spec.bg_rgb)?;
        blur_premul_bgra8(
            &mut canvas,
            plan.canvas_w,
            plan.canvas_h,
            plan.scaled_blur_radius,
        );
        write_png_atomic(
            &factory,
            &spec.out_png_path,
            plan.canvas_w,
            plan.canvas_h,
            &canvas,
        )
    }

    fn decode_cached_png_bgra(&self, png_path: &Path) -> Result<DecodedBitmap, PlatformError> {
        let _com = StaComGuard::ensure_sta();
        let factory = create_wic_factory()?;
        let frame = decode_first_frame(&factory, png_path)?;
        let (w, h) = frame_size(&frame)?;
        let source: IWICBitmapSource = frame
            .cast()
            .map_err(|e| PlatformError::OperationFailed(format!("WIC cast source: {e}")))?;
        let converted = convert_to_pbgra(&factory, &source)?;
        let pixels = copy_source_pixels(&converted, w, h)?;
        let bmp = DecodedBitmap {
            width: w,
            height: h,
            pixels,
            is_thumbnail: false,
        };
        if !bmp.is_valid_premultiplied() {
            return Err(PlatformError::OperationFailed(
                "decoded cached PNG failed premultiplied BGRA8 validation".into(),
            ));
        }
        Ok(bmp)
    }
}

pub(crate) fn create_wic_factory() -> Result<IWICImagingFactory, PlatformError> {
    // SAFETY: Creates the documented in-proc `CLSID_WICImagingFactory` COM object.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| PlatformError::OperationFailed(format!("CLSID_WICImagingFactory: {e}")))
}

pub(crate) fn decode_first_frame(
    factory: &IWICImagingFactory,
    path: &Path,
) -> Result<IWICBitmapFrameDecode, PlatformError> {
    deskr_core::inspect_image_file_header(path).map_err(|e| {
        PlatformError::OperationFailed(format!("image header rejected {}: {e}", path.display()))
    })?;
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: `path_h` is valid UTF-16; opens `path` read-only via WIC decoder.
    let decoder = unsafe {
        factory.CreateDecoderFromFilename(
            PCWSTR(path_h.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("WIC decode {}: {e}", path.display())))?;
    // SAFETY: Frame 0 exists for valid single/multi-frame raster images.
    unsafe { decoder.GetFrame(0) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC GetFrame(0): {e}")))
}

pub(crate) fn frame_size(frame: &IWICBitmapFrameDecode) -> Result<(u32, u32), PlatformError> {
    let mut w = 0u32;
    let mut h = 0u32;
    // SAFETY: `w` and `h` are stack `u32` out-params for `GetSize`.
    unsafe { frame.GetSize(&raw mut w, &raw mut h) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC GetSize: {e}")))?;
    let pixels = u64::from(w).saturating_mul(u64::from(h));
    if w == 0
        || h == 0
        || w > deskr_core::MAX_IMAGE_DIMENSION_PX
        || h > deskr_core::MAX_IMAGE_DIMENSION_PX
        || pixels > deskr_core::MAX_IMAGE_PIXELS
    {
        return Err(PlatformError::OperationFailed(
            "WIC decoded frame dimensions outside safety bounds".into(),
        ));
    }
    Ok((w, h))
}

pub(crate) fn build_canvas_bgra(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    plan: &PreblurCropPlan,
    bg_rgb: u32,
) -> Result<Vec<u8>, PlatformError> {
    let mut canvas = solid_bgra_canvas(plan.canvas_w, plan.canvas_h, bg_rgb);
    if plan.src_crop_px.width <= 0 || plan.src_crop_px.height <= 0 {
        return Ok(canvas);
    }
    let (patch_w, patch_h) = plan.tile_patch_px;
    if patch_w == 0
        || patch_h == 0
        || plan.dest_paste_px.width <= 0
        || plan.dest_paste_px.height <= 0
    {
        return Ok(canvas);
    }

    let source: IWICBitmapSource = frame
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("WIC frame cast: {e}")))?;
    let clipped = clip_source(factory, &source, plan.src_crop_px)?;
    let converted = convert_to_pbgra(factory, &clipped)?;
    let scaled = scale_source(factory, &converted, patch_w, patch_h)?;
    let patch = copy_source_pixels(&scaled, patch_w, patch_h)?;

    if plan.tile_repeat {
        tile_patch_onto_canvas(&mut canvas, &patch, plan);
    } else {
        blit_patch_onto_canvas(
            &mut canvas,
            plan.canvas_w,
            plan.canvas_h,
            &patch,
            plan.dest_paste_px,
        );
    }
    Ok(canvas)
}

fn clip_source(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    crop: RectI32,
) -> Result<IWICBitmapSource, PlatformError> {
    // SAFETY: `factory` creates a valid `IWICBitmapClipper`.
    let clipper: IWICBitmapClipper = unsafe { factory.CreateBitmapClipper() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateBitmapClipper: {e}")))?;
    let wic_rect = WICRect {
        X: crop.x.max(0),
        Y: crop.y.max(0),
        Width: crop.width.max(1),
        Height: crop.height.max(1),
    };
    // SAFETY: `source` and `wic_rect` lie within the decoded frame bounds.
    unsafe { clipper.Initialize(source, &raw const wic_rect) }.map_err(|e| {
        PlatformError::OperationFailed(format!("IWICBitmapClipper::Initialize: {e}"))
    })?;
    clipper
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("WIC clipper cast: {e}")))
}

pub(crate) fn convert_to_pbgra(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
) -> Result<IWICBitmapSource, PlatformError> {
    // SAFETY: `factory` creates a valid `IWICFormatConverter`.
    let conv: IWICFormatConverter = unsafe { factory.CreateFormatConverter() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateFormatConverter: {e}")))?;
    let dst_fmt = GUID_WICPixelFormat32bppPBGRA;
    // SAFETY: Converts source pixels into premultiplied 32-bit BGRA (`GUID_WICPixelFormat32bppPBGRA`).
    unsafe {
        conv.Initialize(
            source,
            &raw const dst_fmt,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("IWICFormatConverter::Initialize: {e}")))?;
    conv.cast()
        .map_err(|e| PlatformError::OperationFailed(format!("WIC converter cast: {e}")))
}

pub(crate) fn scale_source(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    dst_w: u32,
    dst_h: u32,
) -> Result<IWICBitmapSource, PlatformError> {
    // SAFETY: `factory` creates a valid `IWICBitmapScaler`.
    let scaler: IWICBitmapScaler = unsafe { factory.CreateBitmapScaler() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateBitmapScaler: {e}")))?;
    // SAFETY: Downsamples `source` to `(dst_w, dst_h)` using Fant interpolation.
    unsafe { scaler.Initialize(source, dst_w, dst_h, WICBitmapInterpolationModeFant) }.map_err(
        |e| PlatformError::OperationFailed(format!("IWICBitmapScaler::Initialize: {e}")),
    )?;
    scaler
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("WIC scaler cast: {e}")))
}

pub(crate) fn copy_source_pixels(
    source: &IWICBitmapSource,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, PlatformError> {
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| PlatformError::OperationFailed("WIC stride overflow".into()))?;
    let total = (stride as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| PlatformError::OperationFailed("WIC pixel buffer overflow".into()))?;
    let mut pixels = vec![0u8; total];
    // SAFETY: `pixels` is exactly `stride * height` bytes matching `32bppPBGRA`.
    unsafe { source.CopyPixels(std::ptr::null(), stride, &mut pixels) }
        .map_err(|e| PlatformError::OperationFailed(format!("WIC CopyPixels: {e}")))?;
    Ok(pixels)
}
