//! Backend-agnostic 2D geometry and RTL layout mirroring primitives.

use crate::LayoutDirection;

/// 2D point in device-independent pixels (DIPs).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// Horizontal coordinate in DIPs.
    pub x: f32,
    /// Vertical coordinate in DIPs.
    pub y: f32,
}

impl Point {
    /// Creates a point at `(x, y)`.
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// 2D size in device-independent pixels (DIPs).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    /// Width in DIPs.
    pub width: f32,
    /// Height in DIPs.
    pub height: f32,
}

impl Size {
    /// Creates a size with `width` and `height`.
    #[must_use]
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rectangle in DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left coordinate in DIPs.
    pub x: f32,
    /// Top coordinate in DIPs.
    pub y: f32,
    /// Width in DIPs.
    pub width: f32,
    /// Height in DIPs.
    pub height: f32,
}

impl Rect {
    /// Creates a rectangle from origin `(x, y)` and `(width, height)`.
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Right edge (`x + width`).
    #[must_use]
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge (`y + height`).
    #[must_use]
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Returns `true` when width or height is non-positive.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    /// Returns `true` if `pt` lies inside `[x, right) x [y, bottom)`.
    #[must_use]
    pub fn contains(self, pt: Point) -> bool {
        pt.x >= self.x && pt.x < self.right() && pt.y >= self.y && pt.y < self.bottom()
    }

    /// Returns a rectangle shrunk by `insets`, clamping dimensions at zero.
    #[must_use]
    pub fn inset(self, insets: Insets) -> Self {
        let w = (self.width - insets.left - insets.right).max(0.0);
        let h = (self.height - insets.top - insets.bottom).max(0.0);
        Self {
            x: self.x + insets.left,
            y: self.y + insets.top,
            width: w,
            height: h,
        }
    }

    /// Returns the bounding union of `self` and an optional `other` rectangle.
    #[must_use]
    pub fn union(self, other: Option<Self>) -> Self {
        let Some(o) = other else {
            return self;
        };
        if self.is_empty() {
            return o;
        }
        if o.is_empty() {
            return self;
        }
        let left = self.x.min(o.x);
        let top = self.y.min(o.y);
        let right = self.right().max(o.right());
        let bottom = self.bottom().max(o.bottom());
        Self::new(left, top, right - left, bottom - top)
    }

    /// Returns the intersection of `self` and `other`, or `None` when disjoint or empty.
    #[must_use]
    pub fn intersect(self, other: Self) -> Option<Self> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= left || bottom <= top {
            None
        } else {
            Some(Self::new(left, top, right - left, bottom - top))
        }
    }
}

/// Edge padding/margin insets in DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Insets {
    /// Left inset.
    pub left: f32,
    /// Top inset.
    pub top: f32,
    /// Right inset.
    pub right: f32,
    /// Bottom inset.
    pub bottom: f32,
}

impl Insets {
    /// Uniform insets on all four sides.
    #[must_use]
    pub const fn uniform(value: f32) -> Self {
        Self {
            left: value,
            top: value,
            right: value,
            bottom: value,
        }
    }
}

/// Logical horizontal alignment resolved against [`LayoutDirection`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HorizontalAlign {
    /// Start edge (left in LTR, right in RTL).
    #[default]
    Leading,
    /// Horizontally centered.
    Center,
    /// End edge (right in LTR, left in RTL).
    Trailing,
}

/// Mirrors `rect` horizontally inside a container of `container_width` when `direction` is RTL.
#[must_use]
pub fn mirror_rect(container_width: f32, rect: Rect, direction: LayoutDirection) -> Rect {
    match direction {
        LayoutDirection::Ltr => rect,
        LayoutDirection::Rtl => Rect::new(
            (container_width - (rect.x + rect.width)).max(0.0),
            rect.y,
            rect.width,
            rect.height,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_rect_flips_x_only_in_rtl() {
        let r = Rect::new(16.0, 8.0, 100.0, 32.0);
        assert_eq!(mirror_rect(420.0, r, LayoutDirection::Ltr), r);
        assert_eq!(
            mirror_rect(420.0, r, LayoutDirection::Rtl),
            Rect::new(304.0, 8.0, 100.0, 32.0)
        );
    }

    #[test]
    fn rect_inset_and_union_behave_cleanly() {
        let base = Rect::new(10.0, 20.0, 100.0, 50.0);
        let inner = base.inset(Insets::uniform(8.0));
        assert_eq!(inner, Rect::new(18.0, 28.0, 84.0, 34.0));
        assert!(inner.contains(Point::new(18.0, 28.0)));
        assert!(!inner.contains(Point::new(102.0, 28.0)));

        let second = Rect::new(90.0, 10.0, 40.0, 80.0);
        let merged = base.union(Some(second));
        assert_eq!(merged, Rect::new(10.0, 10.0, 120.0, 80.0));
        assert_eq!(
            base.intersect(second),
            Some(Rect::new(90.0, 20.0, 20.0, 50.0))
        );
        assert_eq!(base.intersect(Rect::new(200.0, 200.0, 10.0, 10.0)), None);
    }
}
