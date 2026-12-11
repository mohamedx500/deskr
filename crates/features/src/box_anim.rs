//! Interruptible per-box animation coordinator (`motion.toml` springs, reflow, hover-peek, fade).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use deskr_anim::{Easing, MotionClock, TweenState};
use deskr_core::{BoxId, BoxPlacement, ItemId, MotionConfig, WorkspaceState};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::BOX_HEADER_HEIGHT_DIP;

use crate::box_anim_state::{
    BoxAnimState, BoxSyncPrefs, box_header_height_dip, effective_fade_secs, secs,
    should_cross_fade, should_snap_all,
};

/// Near-edge anti-flicker grace delay (ms) before an auto-rollup box collapses after cursor leave.
pub const AUTO_ROLLUP_DELAY_MS: u64 = 120;
/// Near-instant collapse delay (ms) when the cursor has clearly moved well away from the box.
pub const AUTO_ROLLUP_FAR_DELAY_MS: u64 = 20;
/// Distance outside box bounds (DIP) beyond which cursor departure is treated as clearly away.
pub const AUTO_ROLLUP_FAR_MARGIN_DIP: f32 = 36.0;

/// Result produced each animation tick by [`BoxAnimRegistry::step`].
#[derive(Debug, Clone, Default)]
pub struct AnimStepResult {
    /// Boxes whose visual state changed and require re-rendering.
    pub dirty_boxes: Vec<BoxId>,
    /// True while at least one spring or tween is still running.
    pub any_active: bool,
    /// Earliest cursor-away fade deadline when idle-waiting for a delayed fade.
    pub next_deadline: Option<Instant>,
}

/// Snapshot of a box's interpolated animation values for rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoxAnimSnapshot {
    /// Visual X in DIPs.
    pub x: f32,
    /// Visual Y in DIPs.
    pub y: f32,
    /// Visual width in DIPs.
    pub width: f32,
    /// Expanded target height in DIPs.
    pub expanded_height: f32,
    /// Clipped visual height in DIPs (`BOX_HEADER_HEIGHT_DIP..=expanded_height`).
    pub animated_height: f32,
    /// Combined opacity (`open_opacity * cursor_opacity`).
    pub surface_opacity: f32,
    /// Open/close spring opacity (`0.0..=1.0`, used directly in high-contrast mode).
    pub open_opacity: f32,
    /// Active target opacity applied to the box backdrop (`dbox.opacity`).
    pub backdrop_opacity: f32,
    /// Whole-surface composition opacity (`open_opacity * cursor_fade_ratio`).
    pub visual_opacity: f32,
    /// Tab switch transition progress (`0.0..=1.0`).
    pub tab_switch_progress: f32,
    /// Whether pointer is currently inside this box.
    pub pointer_inside: bool,
    /// True when the box is visually rolled up (manual collapse or active hover auto-rollup).
    pub is_rolled_up: bool,
}

/// Manages interruptible springs, tweens, and cursor-away deadlines for all desktop boxes.
#[derive(Debug, Default)]
pub struct BoxAnimRegistry {
    boxes: BTreeMap<BoxId, BoxAnimState>,
    clock: MotionClock,
}

impl BoxAnimRegistry {
    /// Synchronizes tracked boxes with `workspace` and `placements` using default fade/font settings.
    pub fn sync_workspace(
        &mut self, workspace: &WorkspaceState, placements: &BTreeMap<BoxId, BoxPlacement>,
        boxes_visible: bool, motion: &MotionConfig, os_reduce: bool,
    ) {
        self.sync_workspace_with_prefs(
            workspace, placements, boxes_visible, motion, os_reduce, true, 13.0, 1.0,
        );
    }

    /// Synchronizes tracked boxes with `workspace`, `placements`, cursor-away fade flag, and font scale.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_workspace_with_prefs(
        &mut self, workspace: &WorkspaceState, placements: &BTreeMap<BoxId, BoxPlacement>,
        boxes_visible: bool, motion: &MotionConfig, os_reduce: bool,
        cursor_away_fade_enabled: bool, default_title_font_size_dip: f32, text_scale: f32,
    ) {
        self.boxes.retain(|id, _| workspace.boxes.iter().any(|b| b.id == *id));
        let instant_mode = should_snap_all(motion, os_reduce);
        let prefs = BoxSyncPrefs { motion, os_reduce, instant_mode, cursor_away_fade_enabled };
        for dbox in &workspace.boxes {
            let Some(pl) = placements.get(&dbox.id) else { continue; };
            let hdr_h = box_header_height_dip(dbox, default_title_font_size_dip, text_scale);
            let vis = boxes_visible && pl.visible;
            let entry = self.boxes.entry(dbox.id).or_insert_with(|| {
                BoxAnimState::from_placement(
                    pl, dbox.opacity, dbox.away_opacity, hdr_h, dbox.auto_rollup, boxes_visible,
                    !instant_mode && vis,
                )
            });
            entry.sync_from_doc(dbox, pl, hdr_h, vis, &prefs);
        }
    }

    /// Snaps geometry springs for `box_id` so interactive move/resize drags track 1:1.
    pub fn snap_geometry_for(&mut self, box_id: BoxId) {
        if let Some(st) = self.boxes.get_mut(&box_id) {
            st.snap_geometry();
            st.drag_snap_pending = true;
        }
    }

    /// Notifies that the pointer entered `box_id` (cancels fade/rollup delays, expands on hover).
    pub fn on_pointer_enter(&mut self, box_id: BoxId, motion: &MotionConfig, os_reduce: bool) {
        if let Some(st) = self.boxes.get_mut(&box_id) {
            st.apply_pointer_enter(motion, os_reduce);
        }
    }

    /// Ensures `pointer_inside` is active when pointer movement arrives inside `box_id`.
    pub fn on_pointer_move_ensure_inside(
        &mut self,
        box_id: BoxId,
        motion: &MotionConfig,
        os_reduce: bool,
    ) -> bool {
        let needs_enter = self
            .boxes
            .get(&box_id)
            .is_some_and(|st| !st.pointer_inside || st.rollup_deadline.is_some());
        if needs_enter {
            self.on_pointer_enter(box_id, motion, os_reduce);
        }
        needs_enter
    }

    /// Notifies that the pointer left `box_id` using the near-edge auto-rollup grace delay.
    #[allow(clippy::too_many_arguments)]
    pub fn on_pointer_leave(
        &mut self, box_id: BoxId, now: Instant, fade_enabled: bool, delay_ms: u32,
        hold_open: bool, motion: &MotionConfig, os_reduce: bool,
    ) {
        self.on_pointer_leave_with_proximity(
            box_id, now, fade_enabled, delay_ms, hold_open, false, motion, os_reduce,
        );
    }

    /// Notifies that the pointer left `box_id`, fast-tracking collapse when `far_away` is `true`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_pointer_leave_with_proximity(
        &mut self, box_id: BoxId, now: Instant, fade_enabled: bool, delay_ms: u32,
        hold_open: bool, far_away: bool, motion: &MotionConfig, os_reduce: bool,
    ) {
        let Some(st) = self.boxes.get_mut(&box_id) else { return; };
        st.pointer_inside = false;
        st.hover_item = None;
        st.hold_open = hold_open;
        if st.auto_rollup {
            if !hold_open && !st.auto_rolled_up {
                let wait = if far_away { AUTO_ROLLUP_FAR_DELAY_MS } else { AUTO_ROLLUP_DELAY_MS };
                st.rollup_deadline = Some(now + Duration::from_millis(wait));
            }
        } else if st.target_rolled_up && !hold_open {
            st.height_spring.retarget(st.header_height_dip);
            if should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce) {
                st.height_spring.snap();
            }
        }
        st.away_deadline = (fade_enabled && !hold_open)
            .then(|| now + Duration::from_millis(u64::from(delay_ms)));
    }

    /// Returns `true` while any box is waiting out an auto-rollup grace deadline.
    #[must_use]
    pub fn has_pending_rollup_deadline(&self) -> bool {
        self.boxes.values().any(|s| s.rollup_deadline.is_some())
    }

    /// Returns `true` when `box_id` currently has a pending auto-rollup collapse deadline.
    #[must_use]
    pub fn has_pending_rollup_for(&self, box_id: BoxId) -> bool {
        self.boxes.get(&box_id).is_some_and(|s| s.rollup_deadline.is_some())
    }

    /// Pulls a pending auto-rollup deadline on `box_id` forward to `now` on clear cursor departure.
    pub fn expedite_rollup_now(&mut self, box_id: BoxId, now: Instant) -> bool {
        let Some(st) = self.boxes.get_mut(&box_id) else { return false; };
        if st.rollup_deadline.is_some() && !st.pointer_inside && !st.hold_open {
            st.rollup_deadline = Some(now);
            return true;
        }
        false
    }

    /// Reconciles transient hold-open state (drag-over, menu, rename, filter) for `box_id`.
    pub fn sync_hold_open(
        &mut self,
        box_id: BoxId,
        hold_open: bool,
        now: Instant,
        motion: &MotionConfig,
        os_reduce: bool,
    ) -> bool {
        self.boxes.get_mut(&box_id).is_some_and(|st| {
            st.apply_hold_open(hold_open, now, AUTO_ROLLUP_DELAY_MS, motion, os_reduce)
        })
    }

    /// Manually flips collapsed/expanded state on a box with `auto_rollup` active.
    pub fn toggle_auto_rollup_now(&mut self, box_id: BoxId, motion: &MotionConfig, os_reduce: bool) {
        let Some(st) = self.boxes.get_mut(&box_id) else { return; };
        st.rollup_deadline = None;
        st.auto_rolled_up = !st.auto_rolled_up;
        let h = if st.auto_rolled_up { st.header_height_dip } else { st.rect_h.target.max(st.header_height_dip) };
        st.height_spring.retarget(h);
        if should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce) {
            st.height_spring.snap();
        }
    }

    /// Triggers tab-switch tween animation on `box_id`.
    pub fn on_tab_switched(&mut self, box_id: BoxId, motion: &MotionConfig, os_reduce: bool) {
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return;
        };
        st.tab_switch = TweenState::settled(0.0);
        let dur = if should_snap_all(motion, os_reduce) {
            0.0
        } else if should_cross_fade(motion, os_reduce) {
            secs(motion.transitions.cross_fade_ms)
        } else {
            secs(motion.transitions.tab_switch_ms)
        };
        st.tab_switch
            .start_or_retarget(1.0, dur, Easing::EaseOutCubic);
    }

    /// Starts/updates item hover highlight tween on `box_id`.
    pub fn on_item_hover(
        &mut self,
        box_id: BoxId,
        item_id: Option<ItemId>,
        motion: &MotionConfig,
        os_reduce: bool,
    ) {
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return;
        };
        let Some(id) = item_id else {
            st.hover_item = None;
            return;
        };
        if st.hover_item.as_ref().is_some_and(|(cur, _)| *cur == id) {
            return;
        }
        let mut tw = TweenState::settled(0.0);
        let dur = if should_snap_all(motion, os_reduce) {
            0.0
        } else {
            secs(motion.transitions.hover_ms)
        };
        tw.start_or_retarget(1.0, dur, Easing::EaseOutQuad);
        st.hover_item = Some((id, tw));
    }

    /// Advances all active springs, tweens, and cursor-away deadlines; returns `0` active when settled.
    pub fn step(
        &mut self,
        now: Instant,
        motion: &MotionConfig,
        os: &OsVisualPreferences,
    ) -> AnimStepResult {
        let mut dirty_boxes = Vec::new();
        let mut next_deadline: Option<Instant> = None;
        let fade_dur = effective_fade_secs(motion, os.reduce_animations);

        let snap_all = should_snap_all(motion, os.reduce_animations);
        let snap_geom = should_cross_fade(motion, os.reduce_animations);
        for (&box_id, st) in &mut self.boxes {
            if st.step_deadlines(now, fade_dur, snap_all || snap_geom, &mut next_deadline) {
                dirty_boxes.push(box_id);
            }
        }

        let any_before = self.boxes.values().any(BoxAnimState::has_active);
        let dt = self.clock.begin_frame(now, any_before);
        if !any_before {
            return AnimStepResult {
                dirty_boxes,
                any_active: false,
                next_deadline,
            };
        }

        for (&box_id, st) in &mut self.boxes {
            if st.has_active() {
                st.step_active(dt, motion, snap_all, snap_geom);
                if !dirty_boxes.contains(&box_id) {
                    dirty_boxes.push(box_id);
                }
            }
        }

        let any_active = self.boxes.values().any(BoxAnimState::has_active);
        if !any_active {
            self.clock.reset();
        }
        AnimStepResult {
            dirty_boxes,
            any_active,
            next_deadline,
        }
    }

    /// Returns `true` if any spring/tween is still animating.
    #[must_use]
    pub fn any_active(&self) -> bool {
        self.boxes.values().any(BoxAnimState::has_active)
    }

    /// Returns the earliest armed cursor-away fade or auto-rollup deadline, if any.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.boxes
            .values()
            .flat_map(|s| [s.away_deadline, s.rollup_deadline])
            .flatten()
            .min()
    }

    /// Returns the current interpolated snapshot for `box_id`.
    #[must_use]
    pub fn snapshot(&self, box_id: BoxId) -> Option<BoxAnimSnapshot> {
        let st = self.boxes.get(&box_id)?;
        let hdr_h = st.header_height_dip.max(BOX_HEADER_HEIGHT_DIP);
        let exp_h = st.rect_h.value.max(hdr_h);
        let open_opacity = st.open_opacity.value.clamp(0.0, 1.0);
        let cur_opacity = st.cursor_opacity.value().clamp(0.0, 1.0);
        let backdrop_opacity = st.target_active_opacity.max(cur_opacity).clamp(0.0, 1.0);
        let fade_ratio = if backdrop_opacity > 1e-4 {
            (cur_opacity / backdrop_opacity).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(BoxAnimSnapshot {
            x: st.rect_x.value,
            y: st.rect_y.value,
            width: st.rect_w.value.max(160.0),
            expanded_height: exp_h,
            animated_height: st.height_spring.value.clamp(hdr_h, exp_h),
            surface_opacity: (open_opacity * cur_opacity).clamp(0.0, 1.0),
            open_opacity,
            backdrop_opacity,
            visual_opacity: (open_opacity * fade_ratio).clamp(0.0, 1.0),
            tab_switch_progress: st.tab_switch.value().clamp(0.0, 1.0),
            pointer_inside: st.pointer_inside,
            is_rolled_up: st.target_rolled_up || st.auto_rolled_up,
        })
    }

    /// Returns hover alpha (`0.0..=1.0`) for `item_id` inside `box_id`.
    #[must_use]
    pub fn item_hover_alpha(&self, box_id: BoxId, item_id: ItemId) -> f32 {
        self.boxes
            .get(&box_id)
            .and_then(|s| s.hover_item.as_ref())
            .filter(|(id, _)| *id == item_id)
            .map_or(0.0, |(_, tw)| tw.value())
    }
}

#[cfg(test)]
#[path = "box_anim_tests.rs"]
mod tests;
