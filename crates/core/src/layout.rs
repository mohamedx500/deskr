//! Box layout, snapping, freeze enforcement, monitor topology keys, and item slot math.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::BoxId;

pub use crate::layout_slots::{
    ItemSlot, compute_item_slots, compute_max_scroll_dip, scroll_offset_to_reveal_index,
    visible_item_range,
};
pub use crate::layout_topology::{
    dip_to_px, placement_to_screen_px, px_to_dip, resolve_topology_placements,
};

/// Floating-point DIP rectangle used for layout and hit-testing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectDip {
    /// Left coordinate in DIPs.
    pub x: f32,
    /// Top coordinate in DIPs.
    pub y: f32,
    /// Width in DIPs (`>= 0`).
    pub width: f32,
    /// Height in DIPs (`>= 0`).
    pub height: f32,
}

impl RectDip {
    /// Creates a [`RectDip`] from `(x, y, width, height)`.
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns the right edge `x + width`.
    #[must_use]
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    /// Returns the bottom edge `y + height`.
    #[must_use]
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    /// Returns `true` when all coordinates are finite and size is non-negative.
    #[must_use]
    pub fn is_finite_non_neg(self) -> bool {
        self.x.is_finite()
            && self.y.is_finite()
            && self.width.is_finite()
            && self.height.is_finite()
            && self.width >= 0.0
            && self.height >= 0.0
    }
}

/// Integer pixel rectangle used for OS monitor bounds and work areas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RectI32 {
    /// Left coordinate in physical pixels.
    pub x: i32,
    /// Top coordinate in physical pixels.
    pub y: i32,
    /// Width in physical pixels.
    pub width: i32,
    /// Height in physical pixels.
    pub height: i32,
}

impl RectI32 {
    /// Creates a [`RectI32`] from `(x, y, width, height)`.
    #[must_use]
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Canonical monitor geometry and DPI descriptor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MonitorDescriptor {
    /// OS-stable monitor identifier (e.g., device path or `DISPLAY1`).
    pub stable_id: String,
    /// Full monitor bounds in virtual desktop physical pixels.
    pub bounds_px: RectI32,
    /// Usable work area excluding taskbar in physical pixels.
    pub work_area_px: RectI32,
    /// Effective monitor DPI (`96` = 100%).
    pub dpi: u32,
    /// Whether this monitor is the primary display.
    pub is_primary: bool,
}

/// Deterministic canonical key identifying a connected monitor topology.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MonitorTopologyKey(Vec<MonitorDescriptor>);

impl MonitorTopologyKey {
    /// Builds a canonical topology key by sorting monitor descriptors deterministically.
    #[must_use]
    pub fn from_monitors(monitors: &[MonitorDescriptor]) -> Self {
        let mut sorted = monitors.to_vec();
        sorted.sort();
        Self(sorted)
    }

    /// Returns the sorted monitor descriptors forming this topology key.
    #[must_use]
    pub fn monitors(&self) -> &[MonitorDescriptor] {
        &self.0
    }

    /// Returns the primary monitor or falls back to the first descriptor.
    #[must_use]
    pub fn primary_or_first(&self) -> Option<&MonitorDescriptor> {
        self.0
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| self.0.first())
    }
}

/// Per-box layout placement within a monitor topology.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoxPlacement {
    /// Target monitor `stable_id`.
    pub monitor_id: String,
    /// Box bounds in monitor-relative or virtual DIPs.
    pub rect_dip: RectDip,
    /// Relative z-order among desktop boxes.
    pub z_order: u32,
    /// When `true`, moving or resizing the box is rejected (`CoreError::BoxFrozen`).
    pub frozen: bool,
    /// Whether the box is currently rolled up to its title bar.
    pub rolled_up: bool,
    /// Whether the box is visible on the desktop layer.
    pub visible: bool,
    /// Whether the box is currently maximized to the monitor work area.
    #[serde(default)]
    pub maximized: bool,
    /// Saved bounds prior to maximizing, used for smooth restore.
    #[serde(default)]
    pub restore_rect_dip: Option<RectDip>,
}

impl Default for BoxPlacement {
    fn default() -> Self {
        Self {
            monitor_id: String::new(),
            rect_dip: RectDip {
                x: 32.0,
                y: 32.0,
                width: 320.0,
                height: 240.0,
            },
            z_order: 0,
            frozen: false,
            rolled_up: false,
            visible: true,
            maximized: false,
            restore_rect_dip: None,
        }
    }
}

/// Snapping thresholds and minimum dimensions in DIPs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SnapConfig {
    /// Grid step in DIPs (multiple of 4 px design grid).
    pub grid_step_dip: f32,
    /// Enable grid snapping.
    pub snap_to_grid: bool,
    /// Enable monitor work-area edge snapping.
    pub snap_to_edges: bool,
    /// Enable sibling box edge/gap snapping.
    pub snap_to_boxes: bool,
    /// Distance threshold for snapping to work-area edges.
    pub edge_threshold_dip: f32,
    /// Distance threshold for snapping to peer boxes.
    pub box_threshold_dip: f32,
    /// Preferred spacing gap when snapping alongside peer boxes.
    pub box_gap_dip: f32,
    /// Minimum box width in DIPs.
    pub min_width_dip: f32,
    /// Minimum box height in DIPs.
    pub min_height_dip: f32,
}

impl Default for SnapConfig {
    fn default() -> Self {
        Self {
            grid_step_dip: 8.0,
            snap_to_grid: true,
            snap_to_edges: true,
            snap_to_boxes: true,
            edge_threshold_dip: 12.0,
            box_threshold_dip: 12.0,
            box_gap_dip: 8.0,
            min_width_dip: 160.0,
            min_height_dip: 120.0,
        }
    }
}

/// Snaps `candidate` against grid, peer boxes, and `work_area` edges and clamps inside `work_area`.
#[must_use]
pub fn snap_box_rect(
    candidate: RectDip,
    work_area: RectDip,
    peers: &[RectDip],
    cfg: &SnapConfig,
) -> RectDip {
    let area = sanitize_work_area(work_area);
    let min_w = sanitize_positive(cfg.min_width_dip, 160.0).min(area.width);
    let min_h = sanitize_positive(cfg.min_height_dip, 120.0).min(area.height);
    let mut rect = sanitize_candidate(candidate, area, min_w, min_h);

    if cfg.snap_to_grid {
        let step = sanitize_positive(cfg.grid_step_dip, 8.0).max(1.0);
        rect.x = area.x + ((rect.x - area.x) / step).round() * step;
        rect.y = area.y + ((rect.y - area.y) / step).round() * step;
    }
    if cfg.snap_to_boxes {
        snap_to_peers(&mut rect, peers, cfg);
    }
    if cfg.snap_to_edges {
        snap_to_work_area_edges(&mut rect, area, cfg.edge_threshold_dip.max(0.0));
    }
    clamp_rect(rect, area, min_w, min_h)
}

/// Moves a box unless `placement.frozen` is `true`, snapping the resulting placement.
pub fn move_box(
    box_id: BoxId,
    placement: &mut BoxPlacement,
    new_origin: (f32, f32),
    work_area: RectDip,
    peers: &[RectDip],
    cfg: &SnapConfig,
) -> Result<(), CoreError> {
    if placement.frozen {
        return Err(CoreError::BoxFrozen(box_id));
    }
    let candidate = RectDip {
        x: new_origin.0,
        y: new_origin.1,
        width: placement.rect_dip.width,
        height: placement.rect_dip.height,
    };
    placement.rect_dip = snap_box_rect(candidate, work_area, peers, cfg);
    Ok(())
}

/// Moves a box continuously 1:1 during an active drag without mid-drag grid/edge snapping.
pub fn move_box_live(
    box_id: BoxId,
    placement: &mut BoxPlacement,
    new_origin: (f32, f32),
    work_area: RectDip,
    cfg: &SnapConfig,
) -> Result<(), CoreError> {
    let candidate = RectDip {
        x: new_origin.0,
        y: new_origin.1,
        width: placement.rect_dip.width,
        height: placement.rect_dip.height,
    };
    resize_box_live(box_id, placement, candidate, work_area, cfg)
}

/// Resizes a box unless `placement.frozen` is `true`, snapping the resulting bounds.
pub fn resize_box(
    box_id: BoxId,
    placement: &mut BoxPlacement,
    new_rect: RectDip,
    work_area: RectDip,
    peers: &[RectDip],
    cfg: &SnapConfig,
) -> Result<(), CoreError> {
    if placement.frozen {
        return Err(CoreError::BoxFrozen(box_id));
    }
    placement.rect_dip = snap_box_rect(new_rect, work_area, peers, cfg);
    Ok(())
}

/// Resizes a box continuously 1:1 during an active drag without mid-drag grid/edge snapping.
pub fn resize_box_live(
    box_id: BoxId,
    placement: &mut BoxPlacement,
    new_rect: RectDip,
    work_area: RectDip,
    cfg: &SnapConfig,
) -> Result<(), CoreError> {
    if placement.frozen {
        return Err(CoreError::BoxFrozen(box_id));
    }
    let area = sanitize_work_area(work_area);
    let min_w = sanitize_positive(cfg.min_width_dip, 160.0).min(area.width);
    let min_h = sanitize_positive(cfg.min_height_dip, 120.0).min(area.height);
    let sanitized = sanitize_candidate(new_rect, area, min_w, min_h);
    placement.rect_dip = clamp_rect(sanitized, area, min_w, min_h);
    Ok(())
}

fn sanitize_positive(val: f32, fallback: f32) -> f32 {
    if val.is_finite() && val > 0.0 {
        val
    } else {
        fallback
    }
}

pub(crate) fn sanitize_work_area(area: RectDip) -> RectDip {
    if area.is_finite_non_neg() && area.width > 0.0 && area.height > 0.0 {
        area
    } else {
        RectDip {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        }
    }
}

fn sanitize_candidate(candidate: RectDip, area: RectDip, min_w: f32, min_h: f32) -> RectDip {
    if !candidate.is_finite_non_neg() {
        return RectDip {
            x: area.x,
            y: area.y,
            width: min_w,
            height: min_h,
        };
    }
    RectDip {
        x: candidate.x,
        y: candidate.y,
        width: candidate.width.clamp(min_w, area.width),
        height: candidate.height.clamp(min_h, area.height),
    }
}

fn snap_to_peers(rect: &mut RectDip, peers: &[RectDip], cfg: &SnapConfig) {
    let thresh = cfg.box_threshold_dip.max(0.0);
    let gap = cfg.box_gap_dip.max(0.0);
    for peer in peers.iter().copied().filter(|p| p.is_finite_non_neg()) {
        if (rect.x - (peer.right() + gap)).abs() <= thresh {
            rect.x = peer.right() + gap;
        } else if (rect.right() - (peer.x - gap)).abs() <= thresh {
            rect.x = peer.x - gap - rect.width;
        }
        if (rect.y - (peer.bottom() + gap)).abs() <= thresh {
            rect.y = peer.bottom() + gap;
        } else if (rect.bottom() - (peer.y - gap)).abs() <= thresh {
            rect.y = peer.y - gap - rect.height;
        }
    }
}

fn snap_to_work_area_edges(rect: &mut RectDip, area: RectDip, thresh: f32) {
    if (rect.x - area.x).abs() <= thresh {
        rect.x = area.x;
    } else if (rect.right() - area.right()).abs() <= thresh {
        rect.x = area.right() - rect.width;
    }
    if (rect.y - area.y).abs() <= thresh {
        rect.y = area.y;
    } else if (rect.bottom() - area.bottom()).abs() <= thresh {
        rect.y = area.bottom() - rect.height;
    }
}

fn clamp_rect(mut rect: RectDip, area: RectDip, min_w: f32, min_h: f32) -> RectDip {
    rect.width = rect.width.clamp(min_w, area.width);
    rect.height = rect.height.clamp(min_h, area.height);
    let max_x = (area.right() - rect.width).max(area.x);
    let max_y = (area.bottom() - rect.height).max(area.y);
    rect.x = rect.x.clamp(area.x, max_x);
    rect.y = rect.y.clamp(area.y, max_y);
    rect
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
