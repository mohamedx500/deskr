//! Direct2D `DrawOp` interpreter over an active `ID2D1DeviceContext`.

use deskr_ui_kit::{Color, DrawOp, Rect, UiError};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows_numerics::{Matrix3x2, Vector2};

use crate::text::{TextFormatCache, build_text_layout};

pub(crate) fn render_ops(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    fmt_cache: &mut TextFormatCache,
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

fn dispatch_op(
    dc: &ID2D1DeviceContext,
    dwrite: &IDWriteFactory,
    brush: &ID2D1SolidColorBrush,
    fmt_cache: &mut TextFormatCache,
    op: &DrawOp,
    transforms: &mut Vec<Matrix3x2>,
    clip_depth: &mut usize,
) -> Result<(), UiError> {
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
        DrawOp::DrawText { request } => {
            draw_text_op(dc, dwrite, brush, fmt_cache, request)?;
        }
        DrawOp::DrawBitmap { .. } => {}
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
    }
    Ok(())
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
