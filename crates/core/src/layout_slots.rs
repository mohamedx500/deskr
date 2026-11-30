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

/// Computes the exact maximum vertical scroll offset in DIPs for `item_count` items in `content_rect`.
#[must_use]
pub fn compute_max_scroll_dip(content_rect: RectDip, item_count: usize, view: &ViewMode) -> f32 {
    if item_count == 0 || !content_rect.is_finite_non_neg() || content_rect.height <= 0.0 {
        return 0.0;
    }
    let area = sanitize_work_area(content_rect);
    let metrics = slot_metrics(area, view);
    let rows = item_count.div_ceil(metrics.cols);
    let total_h = (rows as f32) * metrics.cell_h;
    (total_h - area.height + 8.0).max(0.0)
}

/// Adjusts `current_scroll_dip` minimally so that item `index` is fully visible inside `content_rect`.
#[must_use]
pub fn scroll_offset_to_reveal_index(
    content_rect: RectDip,
    index: usize,
    item_count: usize,
    view: &ViewMode,
    current_scroll_dip: f32,
) -> f32 {
    let max_scroll = compute_max_scroll_dip(content_rect, item_count, view);
    let cur = if current_scroll_dip.is_finite() {
        current_scroll_dip.clamp(0.0, max_scroll)
    } else {
        0.0
    };
    if item_count == 0 || index >= item_count || content_rect.height <= 0.0 {
        return cur;
    }
    let area = sanitize_work_area(content_rect);
    let metrics = slot_metrics(area, view);
    let row = index / metrics.cols;
    let row_top = (row as f32) * metrics.cell_h;
    let row_bottom = row_top + metrics.item_h + 4.0;
    let next = if row_top < cur {
        row_top
    } else if row_bottom > cur + area.height {
        row_bottom - area.height
    } else {
        cur
    };
    next.clamp(0.0, max_scroll)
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
