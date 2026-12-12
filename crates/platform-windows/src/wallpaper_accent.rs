//! WIC-backed fast wallpaper downsampling (`64x36` RGBA) and perceptual OKLab accent extraction.

use std::path::Path;

use deskr_core::{WallpaperThemeExtract, extract_wallpaper_theme_from_rgba};
use deskr_platform::PlatformError;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppRGBA, IWICBitmapScaler, IWICBitmapSource, IWICFormatConverter,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut,
};
use windows::core::Interface;

use crate::wic_preblur::{StaComGuard, create_wic_factory, decode_first_frame};

const SAMPLE_W: u32 = 64;
const SAMPLE_H: u32 = 36;

/// Decodes `image_path` via WIC into a `64x36` RGBA buffer and extracts perceptual OKLab theme data.
pub fn extract_wallpaper_theme_wic(
    image_path: &Path,
) -> Result<WallpaperThemeExtract, PlatformError> {
    let _com = StaComGuard::ensure_sta();
    let factory = create_wic_factory()?;
    let frame = decode_first_frame(&factory, image_path)?;
    // SAFETY: Creates a WIC bitmap scaler from the initialized factory.
    let scaler: IWICBitmapScaler = unsafe { factory.CreateBitmapScaler() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateBitmapScaler: {e}")))?;
    let frame_src: IWICBitmapSource = frame
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast frame source: {e}")))?;
    // SAFETY: Scales decoded wallpaper frame down to `64x36` using high-quality Fant filtering.
    unsafe {
        scaler.Initialize(
            &frame_src,
            SAMPLE_W,
            SAMPLE_H,
            WICBitmapInterpolationModeFant,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("scaler.Initialize: {e}")))?;
    // SAFETY: Creates a WIC pixel format converter.
    let conv: IWICFormatConverter = unsafe { factory.CreateFormatConverter() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateFormatConverter: {e}")))?;
    let scaled_src: IWICBitmapSource = scaler
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast scaler source: {e}")))?;
    // SAFETY: Converts scaled bitmap into straight `32bppRGBA` for pure-Rust OKLab analysis.
    unsafe {
        conv.Initialize(
            &scaled_src,
            &GUID_WICPixelFormat32bppRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("conv.Initialize: {e}")))?;
    let stride = SAMPLE_W * 4;
    let mut rgba = vec![0u8; (stride * SAMPLE_H) as usize];
    // SAFETY: `rgba` has exact capacity `stride * SAMPLE_H` matching `64x36` RGBA8.
    unsafe { conv.CopyPixels(std::ptr::null(), stride, &mut rgba) }
        .map_err(|e| PlatformError::OperationFailed(format!("CopyPixels: {e}")))?;
    Ok(extract_wallpaper_theme_from_rgba(&rgba, SAMPLE_W, SAMPLE_H))
}
