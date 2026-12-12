//! Per-box interactive selection, RTL keyboard nav, rubber-band, inline rename, and filter state.

use std::collections::{BTreeMap, BTreeSet};

use deskr_core::{BoxId, InstantFilter, ItemId, RectDip};
use deskr_platform::{KeyModifiers, MouseButton};
use deskr_ui_kit::{BoxHitMap, BoxHitTarget, Point};

pub use crate::box_interaction_drag::{BoxDragContext, RubberBandState};
use crate::box_interaction_drag::{
    BoxDragKind, BoxDragState, build_box_drag, scrub_scrollbar_offset, step_box_drag,
};
pub use crate::box_interaction_keys::TabRenameState;

/// Inline item rename buffer state (`F2` or Shell `"rename"` intercept).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRenameState {
    /// Item being renamed.
    pub item_id: ItemId,
    /// Current editable UTF-8 name buffer.
    pub buffer: String,
}

/// High-level interaction action returned to `--host` after processing pointer/keyboard input.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxInteractionAction {
    /// No state change requiring external action.
    None,
    /// Visual state changed; re-render the box.
    Redraw,
    /// Toggle rolled-up state on `box_id`.
    ToggleRollup(BoxId),
    /// Switch active tab inside `box_id`.
    SwitchTab(BoxId, deskr_core::TabId),
    /// Quick-create a new tab inside `box_id` from the on-box `+` button.
    AddTab(BoxId),
    /// Start inline renaming an existing tab pill inside `box_id`.
    BeginTabRename(BoxId, deskr_core::TabId),
    /// Commit inline tab rename in `DesktopDocument`.
    CommitTabRename {
        /// Renamed tab identifier.
        tab_id: deskr_core::TabId,
        /// Trimmed non-empty new tab name.
        new_name: String,
    },
    /// Open the box context menu anchored at optional box-local DIP coordinates.
    OpenBoxMenu {
        /// Target box.
        box_id: BoxId,
        /// Optional box-local `(x_dip, y_dip)` menu anchor.
        anchor_dip: Option<(f32, f32)>,
        /// Optional selected items (`empty` => box header/background menu).
        items: Vec<ItemId>,
    },
    /// Launch selected/focused items via `ShellExecutor::open_item`.
    LaunchItems(Vec<ItemId>),
    /// Start an outbound OLE `DoDragDrop` for `items` in `box_id`.
    StartOutboundDrag {
        /// Source box.
        box_id: BoxId,
        /// Dragged item IDs.
        items: Vec<ItemId>,
    },
    /// Move box origin during title-bar drag.
    MoveBox {
        /// Target box.
        box_id: BoxId,
        /// Proposed monitor-relative origin `(x, y)` in DIPs.
        new_origin: (f32, f32),
    },
    /// Resize box rectangle during edge/corner drag.
    ResizeBox {
        /// Target box.
        box_id: BoxId,
        /// Proposed monitor-relative rectangle in DIPs.
        new_rect: RectDip,
    },
    /// Commit final geometry, optional snapping, and persistence once on pointer release (`WM_LBUTTONUP`).
    FinishBoxDrag {
        /// Target box.
        box_id: BoxId,
        /// Final unconstrained monitor-relative rectangle in DIPs prior to release snap.
        final_rect: RectDip,
        /// `true` when finishing a title-bar move, `false` when finishing an edge/corner resize.
        is_move: bool,
    },
    /// Commit inline rename on disk and in `DesktopDocument`.
    CommitRename {
        /// Renamed item identifier.
        item_id: ItemId,
        /// Trimmed new filename.
        new_name: String,
    },
    /// Delete or recycle selected items.
    DeleteItems {
        /// Owning box.
        box_id: BoxId,
        /// Selected item IDs.
        items: Vec<ItemId>,
    },
}

/// Interactive UI state for a single desktop box.
#[derive(Debug, Clone, Default)]
pub struct BoxInteractionState {
    /// Selected item identifiers.
    pub selected: BTreeSet<ItemId>,
    /// Shift-range anchor item.
    pub anchor: Option<ItemId>,
    /// Focused item for keyboard navigation.
    pub focused: Option<ItemId>,
    /// Active inline rename editor.
    pub rename: Option<InlineRenameState>,
    /// Active inline tab-pill rename editor.
    pub tab_rename: Option<TabRenameState>,
    /// In-box instant filter.
    pub filter: InstantFilter,
    /// Whether the instant filter input is open and focused.
    pub filter_focused: bool,
    /// Vertical scroll offset in DIPs.
    pub scroll_offset_dip: f32,
    /// Active rubber-band drag rectangle.
    pub rubber_band: Option<RubberBandState>,
    /// Pending drag-start candidate before `5 DIP` threshold is crossed.
    drag_candidate: Option<(ItemId, Point)>,
    /// Active box move or resize drag state.
    box_drag: Option<BoxDragState>,
    /// Active scrollbar thumb/track scrub drag.
    scrollbar_drag: bool,
    /// Armed header `...` menu button press waiting for primary button release.
    pending_menu_press: Option<(BoxId, f32, f32)>,
}

/// Maps per-box interaction states keyed by [`BoxId`].
pub type BoxInteractionMap = BTreeMap<BoxId, BoxInteractionState>;

impl BoxInteractionState {
    /// Starts inline rename for `item_id` initialized with `current_name`.
    pub fn begin_rename(&mut self, item_id: ItemId, current_name: &str) {
        self.filter_focused = false;
        self.tab_rename = None;
        self.selected.clear();
        self.selected.insert(item_id);
        self.focused = Some(item_id);
        self.rename = Some(InlineRenameState {
            item_id,
            buffer: current_name.to_owned(),
        });
    }

    /// Focuses the in-box instant filter input (`Ctrl+F` or filter icon click).
    pub fn focus_filter(&mut self) {
        self.rename = None;
        self.tab_rename = None;
        self.filter_focused = true;
    }

    /// Returns `true` when any box move/resize/scrollbar/rubber-band interaction is active.
    #[must_use]
    pub fn is_dragging_box(&self) -> bool {
        self.box_drag.is_some()
    }

    /// Returns `true` when box should stay expanded and never auto-rollup prematurely.
    #[must_use]
    pub fn holds_open(&self) -> bool {
        self.filter_focused
            || !self.filter.query().is_empty()
            || self.rename.is_some()
            || self.tab_rename.is_some()
            || self.box_drag.is_some()
            || self.scrollbar_drag
            || self.rubber_band.is_some()
            || self.pending_menu_press.is_some()
    }

    /// Cancels any active drag, rubber-band, or rename/filter focus cleanly.
    pub fn cancel_active_drag(&mut self) {
        self.drag_candidate = None;
        self.box_drag = None;
        self.scrollbar_drag = false;
        self.rubber_band = None;
        self.pending_menu_press = None;
    }

    /// Handles pointer press inside `box_id` using `hit_map` and `ordered_items`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(
        &mut self,
        box_id: BoxId,
        button: MouseButton,
        x_dip: f32,
        y_dip: f32,
        mods: KeyModifiers,
        hit_map: &BoxHitMap,
        ordered_items: &[ItemId],
        drag_ctx: Option<BoxDragContext>,
    ) -> BoxInteractionAction {
        self.pending_menu_press = None;
        let hit = hit_map.hit_test(x_dip, y_dip);
        if button == MouseButton::Right {
            if let BoxHitTarget::ItemTile { item_id, .. } = hit
                && !self.selected.contains(&item_id)
            {
                self.selected.clear();
                self.selected.insert(item_id);
                self.anchor = Some(item_id);
                self.focused = Some(item_id);
            }
            return BoxInteractionAction::Redraw;
        }
        if button != MouseButton::Left {
            return BoxInteractionAction::None;
        }
        self.rename = None;
        if hit == BoxHitTarget::ScrollbarTrack {
            self.scrollbar_drag = true;
            return self.scrub_scrollbar(y_dip, hit_map);
        }
        self.on_left_mouse_down(box_id, hit, x_dip, y_dip, mods, ordered_items, drag_ctx)
    }

    #[allow(clippy::too_many_arguments)]
    fn on_left_mouse_down(
        &mut self,
        box_id: BoxId,
        hit: BoxHitTarget,
        x_dip: f32,
        y_dip: f32,
        mods: KeyModifiers,
        ordered_items: &[ItemId],
        drag_ctx: Option<BoxDragContext>,
    ) -> BoxInteractionAction {
        match hit {
            BoxHitTarget::RollupButton => BoxInteractionAction::ToggleRollup(box_id),
            BoxHitTarget::TabPill(tab_id) => BoxInteractionAction::SwitchTab(box_id, tab_id),
            BoxHitTarget::AddTabButton => BoxInteractionAction::AddTab(box_id),
            BoxHitTarget::FilterButton | BoxHitTarget::FilterInput => {
                self.filter_focused = true;
                BoxInteractionAction::Redraw
            }
            BoxHitTarget::MenuButton => {
                self.pending_menu_press = Some((box_id, x_dip, y_dip));
                BoxInteractionAction::None
            }
            BoxHitTarget::TitleBar => {
                self.arm_box_drag(box_id, BoxDragKind::Move, drag_ctx);
                BoxInteractionAction::None
            }
            BoxHitTarget::ResizeEdge(edge) => {
                if drag_ctx.is_some_and(|c| !c.rolled_up) {
                    self.arm_box_drag(box_id, BoxDragKind::Resize(edge), drag_ctx);
                }
                BoxInteractionAction::None
            }
            BoxHitTarget::ItemTile { item_id, .. } => {
                self.filter_focused = false;
                self.apply_item_click_selection(item_id, mods, ordered_items);
                self.drag_candidate = Some((item_id, Point::new(x_dip, y_dip)));
                BoxInteractionAction::Redraw
            }
            BoxHitTarget::EmptyContent => {
                self.filter_focused = false;
                if !mods.ctrl && !mods.shift {
                    self.selected.clear();
                }
                let pt = Point::new(x_dip, y_dip);
                self.rubber_band = Some(RubberBandState {
                    origin: pt,
                    current: pt,
                });
                BoxInteractionAction::Redraw
            }
            BoxHitTarget::ScrollbarTrack => BoxInteractionAction::None,
        }
    }

    fn arm_box_drag(&mut self, box_id: BoxId, kind: BoxDragKind, drag_ctx: Option<BoxDragContext>) {
        if let Some(ctx) = drag_ctx {
            self.box_drag = build_box_drag(box_id, kind, ctx);
        }
    }

    /// Updates box drag, rubber-band selection, or triggers outbound OLE drag once threshold passes.
    pub fn on_pointer_move(
        &mut self,
        box_id: BoxId,
        x_dip: f32,
        y_dip: f32,
        cursor_mon_dip: Option<Point>,
        hit_map: &BoxHitMap,
    ) -> BoxInteractionAction {
        if self.scrollbar_drag {
            return self.scrub_scrollbar(y_dip, hit_map);
        }
        if let Some(ref mut drag) = self.box_drag {
            let cur = cursor_mon_dip.unwrap_or_else(|| Point::new(x_dip, y_dip));
            return step_box_drag(box_id, drag, cur);
        }
        if let Some((_id, start)) = self.drag_candidate {
            let dx = x_dip - start.x;
            let dy = y_dip - start.y;
            if dx * dx + dy * dy >= 16.0 {
                self.drag_candidate = None;
                let items: Vec<ItemId> = self.selected.iter().copied().collect();
                if !items.is_empty() {
                    return BoxInteractionAction::StartOutboundDrag { box_id, items };
                }
            }
        }
        if let Some(ref mut rb) = self.rubber_band {
            rb.current = Point::new(x_dip, y_dip);
            let rect = rb.rect();
            self.selected.clear();
            for &(id, item_rect) in hit_map.item_rects() {
                if rect.intersect(item_rect).is_some() {
                    self.selected.insert(id);
                }
            }
            return BoxInteractionAction::Redraw;
        }
        BoxInteractionAction::None
    }

    /// Completes box drag / rubber-band / drag candidate / menu button on mouse button release.
    pub fn on_mouse_up(&mut self, button: MouseButton) -> BoxInteractionAction {
        if button != MouseButton::Left {
            return BoxInteractionAction::None;
        }
        self.drag_candidate = None;
        let finished_drag = self.box_drag.take();
        self.scrollbar_drag = false;
        if let Some(drag) = finished_drag
            && drag.active_moved
        {
            return BoxInteractionAction::FinishBoxDrag {
                box_id: drag.box_id,
                final_rect: drag.last_rect,
                is_move: matches!(drag.kind, BoxDragKind::Move),
            };
        }
        if let Some((box_id, ax, ay)) = self.pending_menu_press.take() {
            return BoxInteractionAction::OpenBoxMenu {
                box_id,
                anchor_dip: Some((ax, ay)),
                items: Vec::new(),
            };
        }
        if self.rubber_band.take().is_some() {
            BoxInteractionAction::Redraw
        } else {
            BoxInteractionAction::None
        }
    }

    /// Handles primary double-click on items (launch) or title bar (roll-up/down).
    pub fn on_double_click(
        &mut self,
        box_id: BoxId,
        x_dip: f32,
        y_dip: f32,
        hit_map: &BoxHitMap,
    ) -> BoxInteractionAction {
        match hit_map.hit_test(x_dip, y_dip) {
            BoxHitTarget::TitleBar => BoxInteractionAction::ToggleRollup(box_id),
            BoxHitTarget::TabPill(tab_id) => BoxInteractionAction::BeginTabRename(box_id, tab_id),
            BoxHitTarget::ItemTile { item_id, .. } => {
                BoxInteractionAction::LaunchItems(vec![item_id])
            }
            _ => BoxInteractionAction::None,
        }
    }

    /// Adjusts vertical scroll offset cleanly on mouse wheel.
    pub fn on_wheel(&mut self, delta_y: f32, max_scroll_dip: f32) -> BoxInteractionAction {
        let next = (self.scroll_offset_dip - delta_y).clamp(0.0, max_scroll_dip.max(0.0));
        if (next - self.scroll_offset_dip).abs() > 0.1 {
            self.scroll_offset_dip = next;
            BoxInteractionAction::Redraw
        } else {
            BoxInteractionAction::None
        }
    }

    fn scrub_scrollbar(&mut self, y_dip: f32, hit_map: &BoxHitMap) -> BoxInteractionAction {
        scrub_scrollbar_offset(y_dip, hit_map, &mut self.scroll_offset_dip)
    }
}

#[cfg(test)]
#[path = "box_interaction_tests.rs"]
mod tests;
