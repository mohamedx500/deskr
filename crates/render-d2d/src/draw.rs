//! Direct2D `DrawOp` interpreter over an active `ID2D1DeviceContext`.

use deskr_ui_kit::{BitmapId, Color, DrawOp, Point, Rect, UiError};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_ROUNDED_RECT,
    ID2D1DeviceContext, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows_numerics::{Matrix3x2, Vector2};

use crate::bitmap::BitmapStore;
use crate::text::{TextFormatCache, build_text_layout};

pub(crate) fn render_ops(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &BitmapStore,
    dpi: f32,
    ops: &[DrawOp],
    base_transform: Matrix3x2,
) -> Result<(), UiError> {
    let init_color = to_d2d_color(Color::TRANSPARENT);
    // SAFETY: `dc` is an active Direct2D device context inside `IDCompositionSurface::BeginDraw`.
    let brush = unsafe { dc.CreateSolidColorBrush(&init_color, None) }
        .map_err(|e| UiError::Backend(format!("CreateSolidColorBrush: {e}")))?;

    let mut transforms = vec![base_transform];
    let mut clip_depth = 0usize;

    for op in ops {
        dispatch_op(
            dc,
            dwrite,
            &brush,
            fmt_cache,
            bitmaps,
            dpi,
            op,
            &mut transforms,
            &mut clip_depth,
        )?;
    }

    while clip_depth > 0 {
        // SAFETY: Pop any remaining clips pushed during this frame.
        unsafe { dc.PopAxisAlignedClip() };
        clip_depth -= 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn dispatch_op(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    brush: &ID2D1SolidColorBrush,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &BitmapStore,
    dpi: f32,
    op: &DrawOp,
    transforms: &mut Vec<Matrix3x2>,
    clip_depth: &mut usize,
) -> Result<(), UiError> {
    match op {
        DrawOp::DrawText { request } => draw_text_op(dc, dwrite, brush, fmt_cache, request)?,
        DrawOp::DrawBitmap {
            bitmap,
            dest,
            opacity,
        } => {
            draw_bitmap_op(dc, bitmaps, dpi, *bitmap, *dest, *opacity)?;
        }
        DrawOp::PushClip { rect } => {
            let clip = to_d2d_rect(*rect);
            // SAFETY: Balanced with `PopAxisAlignedClip` in `PopClip` or `render_ops`.
            unsafe { dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
            *clip_depth += 1;
        }
        DrawOp::PopClip if *clip_depth > 0 => {
            // SAFETY: Matches an earlier `PushAxisAlignedClip`.
            unsafe { dc.PopAxisAlignedClip() };
            *clip_depth -= 1;
        }
        DrawOp::PopClip => {}
        DrawOp::PushTransform { offset, scale } => {
            push_transform_op(dc, transforms, offset.x, offset.y, *scale);
        }
        DrawOp::PopTransform => pop_transform_op(dc, transforms),
        _ => dispatch_shape_op(dc, brush, op),
    }
    Ok(())
}

fn dispatch_shape_op(dc: &ID2D1DeviceContext, brush: &ID2D1SolidColorBrush, op: &DrawOp) {
    match op {
        DrawOp::FillRoundedRect {
            rect,
            radius,
            color,
        } => {
            draw_rounded_rect_op(dc, brush, *rect, *radius, None, *color);
        }
        DrawOp::StrokeRoundedRect {
            rect,
            radius,
            stroke_width,
            color,
        } => {
            draw_rounded_rect_op(dc, brush, *rect, *radius, Some(*stroke_width), *color);
        }
        DrawOp::DrawLine {
            p0,
            p1,
            stroke_width,
            color,
        } => {
            draw_line_op(dc, brush, *p0, *p1, *stroke_width, *color);
        }
        DrawOp::StrokeCircle {
            center,
            radius,
            stroke_width,
            color,
        } => {
            draw_circle_op(dc, brush, *center, *radius, *stroke_width, *color);
        }
        _ => {}
    }
}

fn push_transform_op(
    dc: &ID2D1DeviceContext,
    transforms: &mut Vec<Matrix3x2>,
    ox: f32,
    oy: f32,
    scale: f32,
) {
    let prev = transforms
        .last()
        .copied()
        .unwrap_or_else(Matrix3x2::identity);
    let combined = Matrix3x2::scale(scale, scale) * Matrix3x2::translation(ox, oy) * prev;
    transforms.push(combined);
    // SAFETY: `combined` is a finite 3x2 affine transform.
    unsafe { dc.SetTransform(&combined) };
}

fn pop_transform_op(dc: &ID2D1DeviceContext, transforms: &mut Vec<Matrix3x2>) {
    if transforms.len() > 1 {
        transforms.pop();
    }
    let top = transforms
        .last()
        .copied()
        .unwrap_or_else(Matrix3x2::identity);
    // SAFETY: Restores the previous transform on the stack.
    unsafe { dc.SetTransform(&top) };
}

fn draw_rounded_rect_op(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    rect: Rect,
    radius: f32,
    stroke_width: Option<f32>,
    color: Color,
) {
    let rr = to_rounded_rect(rect, radius);
    // SAFETY: `brush` and `dc` are valid for this draw session.
    unsafe {
        brush.SetColor(&to_d2d_color(color));
        match stroke_width {
            Some(width) => dc.DrawRoundedRectangle(&rr, brush, width, None),
            None => dc.FillRoundedRectangle(&rr, brush),
        }
    }
}

fn draw_line_op(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    p0: Point,
    p1: Point,
    stroke_width: f32,
    color: Color,
) {
    let pt0 = Vector2 { X: p0.x, Y: p0.y };
    let pt1 = Vector2 { X: p1.x, Y: p1.y };
    // SAFETY: `brush` and `dc` are valid within `BeginDraw`/`EndDraw`.
    unsafe {
        brush.SetColor(&to_d2d_color(color));
        dc.DrawLine(pt0, pt1, brush, stroke_width, None);
    }
}

fn draw_circle_op(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    center: Point,
    radius: f32,
    stroke_width: f32,
    color: Color,
) {
    let ellipse = D2D1_ELLIPSE {
        point: Vector2 {
            X: center.x,
            Y: center.y,
        },
        radiusX: radius.max(0.0),
        radiusY: radius.max(0.0),
    };
    // SAFETY: `brush` and `dc` are valid within `BeginDraw`/`EndDraw`.
    unsafe {
        brush.SetColor(&to_d2d_color(color));
        dc.DrawEllipse(&ellipse, brush, stroke_width, None);
    }
}

fn draw_text_op(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    brush: &ID2D1SolidColorBrush,
    fmt_cache: &mut TextFormatCache,
    request: &deskr_ui_kit::TextRequest,
) -> Result<(), UiError> {
    let layout = build_text_layout(dwrite, fmt_cache, request)?;
    if request.bounds.width <= 0.0 || request.bounds.height <= 0.0 {
        return Ok(());
    }
    let origin = Vector2 {
        X: request.bounds.x,
        Y: request.bounds.y,
    };
    let options = if request.single_line {
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP
    } else {
        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT
    };
    // SAFETY: `layout`, `brush`, and `dc` are valid; grayscale AA was set on `dc`.
    unsafe {
        brush.SetColor(&to_d2d_color(request.style.color));
        dc.DrawTextLayout(origin, &layout, brush, options);
    }
    Ok(())
}

fn draw_bitmap_op(
    dc: &ID2D1DeviceContext,
    bitmaps: &BitmapStore,
    dpi: f32,
    bitmap: BitmapId,
    dest: Rect,
    opacity: f32,
) -> Result<(), UiError> {
    if !dest.x.is_finite()
        || !dest.y.is_finite()
        || !dest.width.is_finite()
        || !dest.height.is_finite()
        || dest.width < 0.0
        || dest.height < 0.0
    {
        return Err(UiError::InvalidMetric(
            "DrawBitmap dest must be finite and non-negative",
        ));
    }
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(UiError::InvalidMetric(
            "DrawBitmap opacity must be finite in 0.0..=1.0",
        ));
    }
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

fn to_d2d_color(c: Color) -> D2D1_COLOR_F {
    let [r, g, b, a] = c.to_f32_rgba();
    D2D1_COLOR_F { r, g, b, a }
}

fn to_d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn to_rounded_rect(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let clamped = radius.max(0.0).min(r.width * 0.5).min(r.height * 0.5);
    D2D1_ROUNDED_RECT {
        rect: to_d2d_rect(r),
        radiusX: clamped,
        radiusY: clamped,
    }
}
