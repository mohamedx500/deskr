//! Direct2D bitmap and rounded-rect bitmap brush drawing operations.

use deskr_ui_kit::{BitmapId, Rect, UiError};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_BRUSH_PROPERTIES1, D2D1_BRUSH_PROPERTIES, D2D1_EXTEND_MODE_CLAMP,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR, ID2D1Bitmap,
    ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::core::Interface;
use windows_numerics::Matrix3x2;

use crate::bitmap::BitmapStore;
use crate::draw::{to_d2d_rect, to_rounded_rect};

pub(crate) fn draw_bitmap_op(
    dc: &ID2D1DeviceContext,
    bitmaps: &BitmapStore,
    dpi: f32,
    bitmap: BitmapId,
    dest: Rect,
    opacity: f32,
) -> Result<(), UiError> {
    validate_dest_and_opacity(dest, opacity)?;
    let bmp = bitmaps
        .get(bitmap)
        .ok_or(UiError::BitmapNotFound(bitmap.0))?;
    if dest.width == 0.0 || dest.height == 0.0 || opacity == 0.0 {
        return Ok(());
    }
    // SAFETY: `bmp` is a live `ID2D1Bitmap1` owned by `BitmapStore` on the same `ID2D1Device`.
    let px_size = unsafe { bmp.GetPixelSize() };
    let scale = dpi / 96.0;
    let is_one_to_one = (dest.width * scale - px_size.width as f32).abs() < 0.5
        && (dest.height * scale - px_size.height as f32).abs() < 0.5;
    let interp = if is_one_to_one {
        D2D1_INTERPOLATION_MODE_LINEAR
    } else {
        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC
    };
    let dest_rect = to_d2d_rect(dest);
    // SAFETY: `dc` is active inside `BeginDraw`; `bmp` is valid on the shared `ID2D1Device`.
    unsafe { dc.DrawBitmap(bmp, Some(&dest_rect), opacity, interp, None, None) };
    Ok(())
}

pub(crate) fn draw_rounded_bitmap_op(
    dc: &ID2D1DeviceContext,
    bitmaps: &BitmapStore,
    bitmap: BitmapId,
    src: Option<Rect>,
    dest: Rect,
    radius: f32,
    opacity: f32,
) -> Result<(), UiError> {
    validate_dest_and_opacity(dest, opacity)?;
    if !radius.is_finite() || radius < 0.0 {
        return Err(UiError::InvalidMetric(
            "FillRoundedBitmap radius must be finite and non-negative",
        ));
    }
    let bmp = bitmaps
        .get(bitmap)
        .ok_or(UiError::BitmapNotFound(bitmap.0))?;
    if dest.width == 0.0 || dest.height == 0.0 || opacity == 0.0 {
        return Ok(());
    }
    let Some(transform) = compute_bitmap_brush_transform(bmp, src, dest)? else {
        return Ok(());
    };

    let bmp_base: ID2D1Bitmap = bmp
        .cast()
        .map_err(|e| UiError::Backend(format!("ID2D1Bitmap1 cast: {e}")))?;
    let bmp_props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
    };
    let brush_props = D2D1_BRUSH_PROPERTIES { opacity, transform };
    // SAFETY: `dc` is active inside `BeginDraw` and `bmp_base` shares the same `ID2D1Device`.
    let brush = unsafe { dc.CreateBitmapBrush(&bmp_base, Some(&bmp_props), Some(&brush_props)) }
        .map_err(|e| UiError::Backend(format!("CreateBitmapBrush: {e}")))?;
    let rr = to_rounded_rect(dest, radius);
    // SAFETY: `rr` and `brush` are valid for this draw session.
    unsafe { dc.FillRoundedRectangle(&rr, &brush) };
    Ok(())
}

fn compute_bitmap_brush_transform(
    bmp: &ID2D1Bitmap1,
    src: Option<Rect>,
    dest: Rect,
) -> Result<Option<Matrix3x2>, UiError> {
    // SAFETY: `bmp` is a live `ID2D1Bitmap1` owned by `BitmapStore` on the same `ID2D1Device`.
    let px_size = unsafe { bmp.GetPixelSize() };
    if px_size.width == 0 || px_size.height == 0 {
        return Ok(None);
    }
    let mut bmp_dpi_x = 96.0f32;
    let mut bmp_dpi_y = 96.0f32;
    // SAFETY: Queries the bitmap DPI matching `px_size`.
    unsafe { bmp.GetDpi(&raw mut bmp_dpi_x, &raw mut bmp_dpi_y) };
    let dip_per_px_x = 96.0 / bmp_dpi_x.max(1.0);
    let dip_per_px_y = 96.0 / bmp_dpi_y.max(1.0);
    let (sx, sy, sw, sh) = match src {
        Some(r) => {
            if !r.x.is_finite()
                || !r.y.is_finite()
                || !r.width.is_finite()
                || !r.height.is_finite()
                || r.width <= 0.0
                || r.height <= 0.0
            {
                return Err(UiError::InvalidMetric(
                    "FillRoundedBitmap src must be finite with positive dimensions",
                ));
            }
            (r.x, r.y, r.width, r.height)
        }
        None => (0.0, 0.0, px_size.width as f32, px_size.height as f32),
    };
    let src_dip_x = sx * dip_per_px_x;
    let src_dip_y = sy * dip_per_px_y;
    let scale_x = dest.width / (sw * dip_per_px_x).max(0.001);
    let scale_y = dest.height / (sh * dip_per_px_y).max(0.001);
    Ok(Some(Matrix3x2 {
        M11: scale_x,
        M12: 0.0,
        M21: 0.0,
        M22: scale_y,
        M31: dest.x - src_dip_x * scale_x,
        M32: dest.y - src_dip_y * scale_y,
    }))
}

fn validate_dest_and_opacity(dest: Rect, opacity: f32) -> Result<(), UiError> {
    if !dest.x.is_finite()
        || !dest.y.is_finite()
        || !dest.width.is_finite()
        || !dest.height.is_finite()
        || dest.width < 0.0
        || dest.height < 0.0
    {
        return Err(UiError::InvalidMetric(
            "bitmap dest must be finite and non-negative",
        ));
    }
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(UiError::InvalidMetric(
            "bitmap opacity must be finite in 0.0..=1.0",
        ));
    }
    Ok(())
}
