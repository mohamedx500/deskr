//! Validation helpers for [`crate::scene::DrawOp`] payloads before backend submission.

use crate::UiError;
use crate::geometry::{Point, Rect};
use crate::scene::DrawOp;

pub(crate) fn validate_draw_op(op: &DrawOp) -> Result<(), UiError> {
    match op {
        DrawOp::DrawBitmap { dest, opacity, .. } => {
            validate_bitmap_dest_opacity(*dest, *opacity)?;
        }
        DrawOp::FillRoundedBitmap {
            src,
            dest,
            radius,
            opacity,
            ..
        } => validate_fill_rounded_bitmap(*src, *dest, *radius, *opacity)?,
        DrawOp::DrawLine {
            p0,
            p1,
            stroke_width,
            ..
        } => validate_draw_line(*p0, *p1, *stroke_width)?,
        DrawOp::StrokeCircle {
            center,
            radius,
            stroke_width,
            ..
        } => validate_stroke_circle(*center, *radius, *stroke_width)?,
        DrawOp::FillSuperEllipse { rect, exponent, .. } => {
            validate_superellipse(*rect, *exponent, None)?;
        }
        DrawOp::StrokeSuperEllipse {
            rect,
            exponent,
            stroke_width,
            ..
        } => {
            validate_superellipse(*rect, *exponent, Some(*stroke_width))?;
        }
        _ => {}
    }
    Ok(())
}

fn validate_draw_line(p0: Point, p1: Point, stroke_width: f32) -> Result<(), UiError> {
    if !p0.x.is_finite()
        || !p0.y.is_finite()
        || !p1.x.is_finite()
        || !p1.y.is_finite()
        || !stroke_width.is_finite()
        || stroke_width <= 0.0
    {
        return Err(UiError::InvalidMetric(
            "DrawLine endpoints and stroke_width must be finite and positive",
        ));
    }
    Ok(())
}

fn validate_stroke_circle(center: Point, radius: f32, stroke_width: f32) -> Result<(), UiError> {
    if !center.x.is_finite()
        || !center.y.is_finite()
        || !radius.is_finite()
        || radius < 0.0
        || !stroke_width.is_finite()
        || stroke_width <= 0.0
    {
        return Err(UiError::InvalidMetric(
            "StrokeCircle center, radius, and stroke_width must be valid",
        ));
    }
    Ok(())
}

fn validate_superellipse(rect: Rect, exponent: f32, stroke: Option<f32>) -> Result<(), UiError> {
    if !rect.width.is_finite()
        || !rect.height.is_finite()
        || rect.width < 0.0
        || rect.height < 0.0
        || !exponent.is_finite()
        || exponent < 1.5
    {
        return Err(UiError::InvalidMetric("SuperEllipse rect/exponent invalid"));
    }
    if let Some(sw) = stroke
        && (!sw.is_finite() || sw <= 0.0)
    {
        return Err(UiError::InvalidMetric(
            "StrokeSuperEllipse stroke_width invalid",
        ));
    }
    Ok(())
}

fn validate_fill_rounded_bitmap(
    src: Option<Rect>,
    dest: Rect,
    radius: f32,
    opacity: f32,
) -> Result<(), UiError> {
    validate_bitmap_dest_opacity(dest, opacity)?;
    if !radius.is_finite() || radius < 0.0 {
        return Err(UiError::InvalidMetric(
            "FillRoundedBitmap radius must be finite and non-negative",
        ));
    }
    if let Some(s) = src
        && (!s.x.is_finite()
            || !s.y.is_finite()
            || !s.width.is_finite()
            || !s.height.is_finite()
            || s.width <= 0.0
            || s.height <= 0.0)
    {
        return Err(UiError::InvalidMetric(
            "FillRoundedBitmap src must be finite with positive dimensions",
        ));
    }
    Ok(())
}

fn validate_bitmap_dest_opacity(dest: Rect, opacity: f32) -> Result<(), UiError> {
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
