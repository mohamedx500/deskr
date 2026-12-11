//! Hit-testing regions emitted alongside [`crate::box_scene::build_box_scene`].

use deskr_core::{ItemId, TabId};

use crate::geometry::{Point, Rect};

/// Resize handle border edge inside a desktop box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResizeEdgeKind {
    /// Left border.
    Left,
    /// Right border.
    Right,
    /// Top border.
    Top,
    /// Bottom border.
    Bottom,
    /// Bottom-right (or bottom-left in RTL) corner grip.
    BottomCorner,
}

/// Interactive region returned by [`BoxHitMap::hit_test`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoxHitTarget {
    /// Empty background inside box content area.
    EmptyContent,
    /// Draggable box title bar.
    TitleBar,
    /// Tab pill in the inner tab strip.
    TabPill(TabId),
    /// Quick `+` button immediately after the tab pills to create a new tab.
    AddTabButton,
    /// Roll-up / roll-down chevron button.
    RollupButton,
    /// Box overflow / context menu button.
    MenuButton,
    /// Instant filter toggle button.
    FilterButton,
    /// Active instant filter text box.
    FilterInput,
    /// Item tile or list row inside the active tab.
    ItemTile {
        /// Item identifier.
        item_id: ItemId,
        /// Visual slot index (`0..`).
        slot_idx: usize,
        /// Whether the item is an executable target supporting drop-to-open-with.
        is_executable: bool,
    },
    /// Scrollbar track/thumb region.
    ScrollbarTrack,
    /// Resize border edge.
    ResizeEdge(ResizeEdgeKind),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct HitRectEntry {
    pub(crate) rect: Rect,
    pub(crate) target: BoxHitTarget,
    pub(crate) grants_focus: bool,
}

/// Box-local DIP hit-test table produced symmetrically with rendering (`build_box_scene`).
#[derive(Debug, Clone, Default)]
pub struct BoxHitMap {
    pub(crate) width: f32,
    pub(crate) animated_height: f32,
    pub(crate) content_rect: Rect,
    pub(crate) max_scroll_dip: f32,
    pub(crate) scrollbar_track: Option<Rect>,
    pub(crate) entries: Vec<HitRectEntry>,
    pub(crate) item_rects: Vec<(ItemId, Rect)>,
}

impl BoxHitMap {
    /// Resolves the topmost interactive target at box-local `(x_dip, y_dip)`.
    #[must_use]
    pub fn hit_test(&self, x_dip: f32, y_dip: f32) -> BoxHitTarget {
        let pt = Point::new(x_dip, y_dip);
        if x_dip < 0.0 || y_dip < 0.0 || x_dip > self.width || y_dip > self.animated_height {
            return BoxHitTarget::EmptyContent;
        }
        for entry in self.entries.iter().rev() {
            if entry.rect.contains(pt) {
                return entry.target;
            }
        }
        BoxHitTarget::EmptyContent
    }

    /// Returns rendered `(ItemId, Rect)` bounds for rubber-band intersection and drop targeting.
    #[must_use]
    pub fn item_rects(&self) -> &[(ItemId, Rect)] {
        &self.item_rects
    }

    /// Returns the content viewport rectangle in box-local DIPs.
    #[must_use]
    pub const fn content_rect(&self) -> Rect {
        self.content_rect
    }

    /// Returns the exact maximum vertical scroll offset in DIPs (`0.0` when all items fit).
    #[must_use]
    pub const fn max_scroll_dip(&self) -> f32 {
        self.max_scroll_dip
    }

    /// Returns the scrollbar track rectangle in box-local DIPs when content overflows.
    #[must_use]
    pub const fn scrollbar_track(&self) -> Option<Rect> {
        self.scrollbar_track
    }

    /// Returns local DIP rectangles where clicking should selectively grant keyboard focus.
    #[must_use]
    pub fn interactive_focus_rects(&self) -> Vec<Rect> {
        self.entries
            .iter()
            .filter(|e| e.grants_focus)
            .map(|e| e.rect)
            .collect()
    }
}
