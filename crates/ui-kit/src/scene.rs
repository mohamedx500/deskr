//! Retained draw-op scene graph and surface node primitives.

use deskr_anim::SpringParams;

use crate::geometry::{Point, Rect};
use crate::text::TextRequest;
use crate::tokens::Color;
use crate::{LayoutDirection, UiError};

/// Opaque bitmap handle registered with a renderer backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BitmapId(pub u64);

/// Platform-agnostic vector and text drawing operations inside a [`FrameScene`].
#[derive(Debug, Clone, PartialEq)]
pub enum DrawOp {
    /// Fills a rounded rectangle with `color`.
    FillRoundedRect {
        /// Target bounds in DIPs.
        rect: Rect,
        /// Corner radius in DIPs.
        radius: f32,
        /// Fill color (straight sRGBA).
        color: Color,
    },
    /// Strokes a rounded rectangle outline.
    StrokeRoundedRect {
        /// Target bounds in DIPs.
        rect: Rect,
        /// Corner radius in DIPs.
        radius: f32,
        /// Stroke width in DIPs.
        stroke_width: f32,
        /// Stroke color (straight sRGBA).
        color: Color,
    },
    /// Draws a straight anti-aliased vector line segment.
    DrawLine {
        /// Line start point in DIPs.
        p0: Point,
        /// Line end point in DIPs.
        p1: Point,
        /// Stroke width in DIPs (`> 0.0`).
        stroke_width: f32,
        /// Stroke color (straight sRGBA).
        color: Color,
    },
    /// Strokes a vector circle outline.
    StrokeCircle {
        /// Center point in DIPs.
        center: Point,
        /// Circle radius in DIPs (`>= 0.0`).
        radius: f32,
        /// Stroke width in DIPs (`> 0.0`).
        stroke_width: f32,
        /// Stroke color (straight sRGBA).
        color: Color,
    },
    /// Fills a continuous Lamé super-ellipse (`|x/a|^n + |y/b|^n = 1`, `n=2` circle, `n=4.5` squircle).
    FillSuperEllipse {
        /// Target bounds in DIPs.
        rect: Rect,
        /// Super-ellipse exponent (`2.0..=8.0`).
        exponent: f32,
        /// Fill color (straight sRGBA).
        color: Color,
    },
    /// Strokes a continuous Lamé super-ellipse outline.
    StrokeSuperEllipse {
        /// Target bounds in DIPs.
        rect: Rect,
        /// Super-ellipse exponent (`2.0..=8.0`).
        exponent: f32,
        /// Stroke width in DIPs (`> 0.0`).
        stroke_width: f32,
        /// Stroke color (straight sRGBA).
        color: Color,
    },
    /// Shapes and renders text using the active backend's BiDi/shaping engine.
    DrawText {
        /// Text payload, bounds, and typography style.
        request: TextRequest,
    },
    /// Draws a pre-uploaded bitmap scaled to `dest` with `opacity` (`0.0..=1.0`).
    DrawBitmap {
        /// Registered bitmap identifier.
        bitmap: BitmapId,
        /// Destination bounds in DIPs.
        dest: Rect,
        /// Opacity multiplier in `0.0..=1.0`.
        opacity: f32,
    },
    /// Fills a rounded rectangle by sampling a pre-uploaded bitmap (`src` in bitmap pixels).
    FillRoundedBitmap {
        /// Registered bitmap identifier.
        bitmap: BitmapId,
        /// Optional source rectangle in bitmap pixels (`None` samples the full bitmap).
        src: Option<Rect>,
        /// Destination bounds in DIPs.
        dest: Rect,
        /// Corner radius in DIPs (`>= 0.0`).
        radius: f32,
        /// Opacity multiplier in `0.0..=1.0`.
        opacity: f32,
    },
    /// Pushes an axis-aligned clip rectangle onto the render stack.
    PushClip {
        /// Clip rectangle in DIPs.
        rect: Rect,
    },
    /// Pops the most recent axis-aligned clip rectangle.
    PopClip,
    /// Pushes a 2D translation + uniform scale transform onto the render stack.
    PushTransform {
        /// Translation offset in DIPs.
        offset: Point,
        /// Uniform scale factor (`1.0` = identity).
        scale: f32,
    },
    /// Pops the most recent transform.
    PopTransform,
}

/// Reusable retained frame command list submitted to a [`crate::backend::RendererBackend`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FrameScene {
    /// Logical surface width in DIPs.
    pub width: f32,
    /// Logical surface height in DIPs.
    pub height: f32,
    /// Active container flow direction.
    pub direction: LayoutDirection,
    /// Optional dirty region in DIPs (`None` redraws the full surface).
    pub dirty_rect: Option<Rect>,
    /// Ordered draw operations for this frame.
    pub ops: Vec<DrawOp>,
}

impl FrameScene {
    /// Creates an empty reusable scene with pre-allocated command capacity.
    #[must_use]
    pub fn with_capacity(width: f32, height: f32, direction: LayoutDirection, cap: usize) -> Self {
        Self {
            width,
            height,
            direction,
            dirty_rect: None,
            ops: Vec::with_capacity(cap),
        }
    }

    /// Resets dimensions and clears `ops` without releasing the backing `Vec` allocation.
    pub fn clear_preserving_capacity(
        &mut self,
        width: f32,
        height: f32,
        direction: LayoutDirection,
    ) {
        self.width = width;
        self.height = height;
        self.direction = direction;
        self.dirty_rect = None;
        self.ops.clear();
    }

    /// Appends a [`DrawOp`] to the current frame.
    pub fn push(&mut self, op: DrawOp) {
        self.ops.push(op);
    }

    /// Validates scene dimensions and dirty rectangle before backend submission.
    pub fn validate(&self) -> Result<(), UiError> {
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width < 0.0
            || self.height < 0.0
        {
            return Err(UiError::InvalidMetric(
                "scene dimensions must be non-negative",
            ));
        }
        if let Some(dirty) = self.dirty_rect
            && (!dirty.x.is_finite()
                || !dirty.y.is_finite()
                || !dirty.width.is_finite()
                || !dirty.height.is_finite()
                || dirty.width < 0.0
                || dirty.height < 0.0)
        {
            return Err(UiError::InvalidMetric(
                "dirty_rect must be valid and non-negative",
            ));
        }
        for op in &self.ops {
            validate_draw_op(op)?;
        }
        Ok(())
    }
}

fn validate_draw_op(op: &DrawOp) -> Result<(), UiError> {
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
        } => {
            if !p0.x.is_finite()
                || !p0.y.is_finite()
                || !p1.x.is_finite()
                || !p1.y.is_finite()
                || !stroke_width.is_finite()
                || *stroke_width <= 0.0
            {
                return Err(UiError::InvalidMetric(
                    "DrawLine endpoints and stroke_width must be finite and positive",
                ));
            }
        }
        DrawOp::StrokeCircle {
            center,
            radius,
            stroke_width,
            ..
        } if !center.x.is_finite()
            || !center.y.is_finite()
            || !radius.is_finite()
            || *radius < 0.0
            || !stroke_width.is_finite()
            || *stroke_width <= 0.0 =>
        {
            return Err(UiError::InvalidMetric(
                "StrokeCircle center, radius, and stroke_width must be valid",
            ));
        }
        DrawOp::FillSuperEllipse { rect, exponent, .. } => validate_superellipse(*rect, *exponent, None)?,
        DrawOp::StrokeSuperEllipse { rect, exponent, stroke_width, .. } => {
            validate_superellipse(*rect, *exponent, Some(*stroke_width))?;
        }
        _ => {}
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
        return Err(UiError::InvalidMetric("StrokeSuperEllipse stroke_width invalid"));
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

/// Minimal retained surface node passed to a renderer backend.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneNode {
    /// Logical width in DIPs.
    pub width: f32,
    /// Logical height in DIPs.
    pub height: f32,
    /// Active flow direction.
    pub direction: LayoutDirection,
    /// Spring profile associated with surface transitions.
    pub motion: SpringParams,
}

impl SceneNode {
    /// Validates node dimensions before submitting to a renderer backend.
    pub fn validate(&self) -> Result<(), UiError> {
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width < 0.0
            || self.height < 0.0
        {
            return Err(UiError::InvalidMetric("dimensions must be non-negative"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_scene_reuses_capacity_and_validates() {
        let mut scene = FrameScene::with_capacity(420.0, 320.0, LayoutDirection::Ltr, 16);
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, 420.0, 320.0),
            radius: 12.0,
            color: Color::rgba(24, 26, 32, 208),
        });
        assert!(scene.validate().is_ok());

        let ptr_before = scene.ops.as_ptr();
        scene.clear_preserving_capacity(420.0, 320.0, LayoutDirection::Rtl);
        assert!(scene.ops.is_empty());
        assert_eq!(scene.ops.as_ptr(), ptr_before);
        assert!(scene.validate().is_ok());

        scene.width = -1.0;
        assert!(matches!(scene.validate(), Err(UiError::InvalidMetric(_))));
    }

    #[test]
    fn frame_scene_rejects_non_finite_dirty_rect_metrics() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let rects = [
                Rect::new(bad, 0.0, 10.0, 10.0),
                Rect::new(0.0, bad, 10.0, 10.0),
                Rect::new(0.0, 0.0, bad, 10.0),
                Rect::new(0.0, 0.0, 10.0, bad),
            ];
            for r in rects {
                let mut scene = FrameScene::with_capacity(420.0, 320.0, LayoutDirection::Ltr, 0);
                scene.dirty_rect = Some(r);
                assert!(matches!(scene.validate(), Err(UiError::InvalidMetric(_))));
            }
        }
    }
}
