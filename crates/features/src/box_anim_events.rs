//! Pointer, auto-rollup, tab-switch, and item-hover event handlers for [`BoxAnimRegistry`].

use std::time::{Duration, Instant};

use deskr_anim::{Easing, TweenState};
use deskr_core::{BoxId, ItemId, MotionConfig};

use crate::box_anim::{AUTO_ROLLUP_DELAY_MS, AUTO_ROLLUP_FAR_DELAY_MS, BoxAnimRegistry};
use crate::box_anim_state::{secs, should_cross_fade, should_snap_all};

impl BoxAnimRegistry {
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
        &mut self,
        box_id: BoxId,
        now: Instant,
        fade_enabled: bool,
        delay_ms: u32,
        hold_open: bool,
        motion: &MotionConfig,
        os_reduce: bool,
    ) {
        self.on_pointer_leave_with_proximity(
            box_id,
            now,
            fade_enabled,
            delay_ms,
            hold_open,
            false,
            motion,
            os_reduce,
        );
    }

    /// Notifies that the pointer left `box_id`, fast-tracking collapse when `far_away` is `true`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_pointer_leave_with_proximity(
        &mut self,
        box_id: BoxId,
        now: Instant,
        fade_enabled: bool,
        delay_ms: u32,
        hold_open: bool,
        far_away: bool,
        motion: &MotionConfig,
        os_reduce: bool,
    ) {
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return;
        };
        st.pointer_inside = false;
        st.hover_item = None;
        st.hold_open = hold_open;
        if st.auto_rollup {
            if !hold_open && !st.auto_rolled_up {
                let wait = if far_away {
                    AUTO_ROLLUP_FAR_DELAY_MS
                } else {
                    AUTO_ROLLUP_DELAY_MS
                };
                st.rollup_deadline = Some(now + Duration::from_millis(wait));
            }
        } else if st.target_rolled_up && !hold_open {
            st.height_spring.retarget(st.header_height_dip);
            if should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce) {
                st.height_spring.snap();
            }
        }
        st.away_deadline =
            (fade_enabled && !hold_open).then(|| now + Duration::from_millis(u64::from(delay_ms)));
    }

    /// Returns `true` while any box is waiting out an auto-rollup grace deadline.
    #[must_use]
    pub fn has_pending_rollup_deadline(&self) -> bool {
        self.boxes.values().any(|s| s.rollup_deadline.is_some())
    }

    /// Returns `true` when `box_id` currently has a pending auto-rollup collapse deadline.
    #[must_use]
    pub fn has_pending_rollup_for(&self, box_id: BoxId) -> bool {
        self.boxes
            .get(&box_id)
            .is_some_and(|s| s.rollup_deadline.is_some())
    }

    /// Pulls a pending auto-rollup deadline on `box_id` forward to `now` on clear cursor departure.
    pub fn expedite_rollup_now(&mut self, box_id: BoxId, now: Instant) -> bool {
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return false;
        };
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
    pub fn toggle_auto_rollup_now(
        &mut self,
        box_id: BoxId,
        motion: &MotionConfig,
        os_reduce: bool,
    ) {
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return;
        };
        st.rollup_deadline = None;
        st.auto_rolled_up = !st.auto_rolled_up;
        let h = if st.auto_rolled_up {
            st.header_height_dip
        } else {
            st.rect_h.target.max(st.header_height_dip)
        };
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
}
