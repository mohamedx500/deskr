//! Move and resize drag-state helpers for [`super::box_interaction::BoxInteractionState`].

use deskr_core::{BoxId, RectDip};
use deskr_ui_kit::{Point, Rect, ResizeEdgeKind};

use crate::box_interaction::BoxInteractionAction;

/// Active drag-selection rectangle in box-local DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RubberBandState {
    /// Initial pointer press coordinate.
    pub origin: Point,
    /// Current pointer coordinate.
    pub current: Point,
}

impl RubberBandState {
    /// Normalized non-negative rectangle enclosing `origin` and `current`.
    #[must_use]
    pub fn rect(self) -> Rect {
        let x = self.origin.x.min(self.current.x);
        let y = self.origin.y.min(self.current.y);
        let w = (self.origin.x - self.current.x).abs();
        let h = (self.origin.y - self.current.y).abs();
        Rect::new(x, y, w, h)
    }
}

/// Context describing current box geometry for drag-move and drag-resize.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxDragContext {
    /// Current box placement rectangle in monitor-relative DIPs.
    pub rect_dip: RectDip,
    /// Cursor position in monitor-relative DIPs.
    pub cursor_mon_dip: Point,
    /// Whether box position/size is frozen.
    pub frozen: bool,
    /// Whether box is rolled up to its title bar.
    pub rolled_up: bool,
    /// Whether current layout direction is RTL.
    pub rtl: bool,
    /// Minimum box width in DIPs.
    pub min_width_dip: f32,
    /// Minimum box height in DIPs.
    pub min_height_dip: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BoxDragKind {
    Move,
    Resize(ResizeEdgeKind),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BoxDragState {
    pub(crate) box_id: BoxId,
    pub(crate) kind: BoxDragKind,
    pub(crate) start_cursor_mon_dip: Point,
    pub(crate) start_rect: RectDip,
    pub(crate) last_rect: RectDip,
    pub(crate) rtl: bool,
    pub(crate) min_width_dip: f32,
    pub(crate) min_height_dip: f32,
    pub(crate) active_moved: bool,
}

pub(crate) fn step_box_drag(
    box_id: BoxId,
    drag: &mut BoxDragState,
    cur: Point,
) -> BoxInteractionAction {
    let dx = cur.x - drag.start_cursor_mon_dip.x;
    let dy = cur.y - drag.start_cursor_mon_dip.y;
    if dx == 0.0 && dy == 0.0 {
        return BoxInteractionAction::None;
    }
    match drag.kind {
        BoxDragKind::Move => {
            drag.active_moved = true;
            let new_origin = (drag.start_rect.x + dx, drag.start_rect.y + dy);
            drag.last_rect = RectDip {
                x: new_origin.0,
                y: new_origin.1,
                width: drag.start_rect.width,
                height: drag.start_rect.height,
            };
            BoxInteractionAction::MoveBox { box_id, new_origin }
        }
        BoxDragKind::Resize(edge) => {
            drag.active_moved = true;
            let new_rect = compute_resized_rect(drag, edge, dx, dy);
            drag.last_rect = new_rect;
            BoxInteractionAction::ResizeBox { box_id, new_rect }
        }
    }
}

fn compute_resized_rect(drag: &BoxDragState, edge: ResizeEdgeKind, dx: f32, dy: f32) -> RectDip {
    let mut r = drag.start_rect;
    let min_w = drag.min_width_dip.max(160.0);
    let min_h = drag.min_height_dip.max(120.0);
    let apply_left = |rect: &mut RectDip| {
        let max_dx = (drag.start_rect.width - min_w).max(0.0);
        let cdx = dx.min(max_dx);
        rect.x = drag.start_rect.x + cdx;
        rect.width = (drag.start_rect.width - cdx).max(min_w);
    };
    match edge {
        ResizeEdgeKind::Right => r.width = (drag.start_rect.width + dx).max(min_w),
        ResizeEdgeKind::Left => apply_left(&mut r),
        ResizeEdgeKind::Bottom => r.height = (drag.start_rect.height + dy).max(min_h),
        ResizeEdgeKind::BottomCorner => {
            if drag.rtl {
                apply_left(&mut r);
            } else {
                r.width = (drag.start_rect.width + dx).max(min_w);
            }
            r.height = (drag.start_rect.height + dy).max(min_h);
        }
        ResizeEdgeKind::Top => {}
    }
    r
}

pub(crate) fn build_box_drag(
    box_id: BoxId,
    kind: BoxDragKind,
    ctx: BoxDragContext,
) -> Option<BoxDragState> {
    if ctx.frozen {
        return None;
    }
    Some(BoxDragState {
        box_id,
        kind,
        start_cursor_mon_dip: ctx.cursor_mon_dip,
        start_rect: ctx.rect_dip,
        last_rect: ctx.rect_dip,
        rtl: ctx.rtl,
        min_width_dip: ctx.min_width_dip,
        min_height_dip: ctx.min_height_dip,
        active_moved: false,
    })
}

pub(crate) fn scrub_scrollbar_offset(
    y_dip: f32,
    hit_map: &deskr_ui_kit::BoxHitMap,
    scroll_offset_dip: &mut f32,
) -> BoxInteractionAction {
    let Some(track) = hit_map.scrollbar_track() else {
        return BoxInteractionAction::None;
    };
    let max_s = hit_map.max_scroll_dip().max(0.0);
    if max_s <= 0.0 || track.height <= 1.0 {
        return BoxInteractionAction::None;
    }
    let ratio = (track.height / (track.height + max_s)).clamp(0.1, 1.0);
    let thumb_h = (track.height * ratio).max(20.0);
    let travel = (track.height - thumb_h).max(1.0);
    let t = ((y_dip - track.y - thumb_h * 0.5) / travel).clamp(0.0, 1.0);
    let next = (t * max_s).clamp(0.0, max_s);
    if (next - *scroll_offset_dip).abs() > 0.1 {
        *scroll_offset_dip = next;
        BoxInteractionAction::Redraw
    } else {
        BoxInteractionAction::None
    }
}
