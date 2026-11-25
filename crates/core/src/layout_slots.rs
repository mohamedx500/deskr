//! Item grid/list slot calculation and visible viewport range computation.

use std::ops::Range;

use crate::layout::{RectDip, sanitize_work_area};
use crate::tabs::{BoxViewKind, ViewMode};

/// Computed DIP slot for an item tile or row inside a box content viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemSlot {
    /// Zero-based index into the tab's item slice.
    pub index: usize,
    /// Bounding rectangle in content-area DIPs.
    pub rect_dip: RectDip,
}

/// Computes layout slots for `item_count` items in Grid or List mode, supporting RTL mirroring.
#[must_use]
pub fn compute_item_slots(
    content_rect: RectDip,
    item_count: usize,
    view: &ViewMode,
    scroll_offset_dip: f32,
    rtl: bool,
) -> Vec<ItemSlot> {
    let area = sanitize_work_area(content_rect);
    let scroll = if scroll_offset_dip.is_finite() {
        scroll_offset_dip.max(0.0)
    } else {
        0.0
    };
    let metrics = slot_metrics(area, view);
    let mut slots = Vec::with_capacity(item_count);
    for idx in 0..item_count {
        let col = idx % metrics.cols;
        let row = idx / metrics.cols;
        let logical_x = area.x + (col as f32) * metrics.cell_w;
        let x = if rtl {
            area.right() - metrics.item_w - (col as f32) * metrics.cell_w
        } else {
            logical_x
        };
        let y = area.y + (row as f32) * metrics.cell_h - scroll;
        slots.push(ItemSlot {
            index: idx,
            rect_dip: RectDip {
                x,
                y,
                width: metrics.item_w,
                height: metrics.item_h,
            },
        });
    }
    slots
}

/// Computes the half-open range of item indices intersecting `content_rect` at `scroll_offset_dip`.
#[must_use]
pub fn visible_item_range(
    content_rect: RectDip,
    item_count: usize,
    view: &ViewMode,
    scroll_offset_dip: f32,
) -> Range<usize> {
    if item_count == 0 || !content_rect.is_finite_non_neg() || content_rect.height <= 0.0 {
        return 0..0;
    }
    let scroll = if scroll_offset_dip.is_finite() {
        scroll_offset_dip.max(0.0)
    } else {
        0.0
    };
    let metrics = slot_metrics(content_rect, view);
    let first_row = (scroll / metrics.cell_h).floor().max(0.0) as usize;
    let last_row_excl = ((scroll + content_rect.height) / metrics.cell_h)
        .ceil()
        .max(0.0) as usize;
    let start = first_row.saturating_mul(metrics.cols).min(item_count);
    let end = last_row_excl.saturating_mul(metrics.cols).min(item_count);
    start..end
}

struct SlotMetrics {
    cols: usize,
    cell_w: f32,
    cell_h: f32,
    item_w: f32,
    item_h: f32,
}

fn slot_metrics(area: RectDip, view: &ViewMode) -> SlotMetrics {
    let icon = f32::from(view.icon_size.dip());
    match view.kind {
        BoxViewKind::Grid => {
            let item_w = (icon + 28.0).max(56.0);
            let label_h = if view.show_names { 28.0 } else { 8.0 };
            let item_h = icon + label_h + 8.0;
            let gap = 8.0;
            let cols = ((area.width + gap) / (item_w + gap)).floor().max(1.0) as usize;
            SlotMetrics {
                cols,
                cell_w: item_w + gap,
                cell_h: item_h + gap,
                item_w,
                item_h,
            }
        }
        BoxViewKind::List => {
            let row_h = (icon.min(32.0) + 12.0).max(28.0);
            SlotMetrics {
                cols: 1,
                cell_w: area.width.max(1.0),
                cell_h: row_h + 4.0,
                item_w: area.width.max(1.0),
                item_h: row_h,
            }
        }
    }
}
