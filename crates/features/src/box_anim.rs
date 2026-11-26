//! Interruptible per-box animation coordinator (`motion.toml` springs, reflow, hover-peek, fade).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use deskr_anim::{Easing, MotionClock, TweenState};
use deskr_core::{BoxId, BoxPlacement, ItemId, MotionConfig, WorkspaceState};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::BOX_HEADER_HEIGHT_DIP;

use crate::box_anim_state::{
    BoxAnimState, effective_fade_secs, secs, should_cross_fade, should_snap_all,
};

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
}

/// Manages interruptible springs, tweens, and cursor-away deadlines for all desktop boxes.
#[derive(Debug, Default)]
pub struct BoxAnimRegistry {
    boxes: BTreeMap<BoxId, BoxAnimState>,
    clock: MotionClock,
}

impl BoxAnimRegistry {
    /// Synchronizes tracked boxes with `workspace` and `placements`.
    pub fn sync_workspace(
        &mut self,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        boxes_visible: bool,
        motion: &MotionConfig,
        os_reduce: bool,
    ) {
        self.boxes
            .retain(|id, _| workspace.boxes.iter().any(|b| b.id == *id));
        let instant_mode = should_snap_all(motion, os_reduce);
        for dbox in &workspace.boxes {
            let Some(pl) = placements.get(&dbox.id) else {
                continue;
            };
            let vis = boxes_visible && pl.visible;
            let h_target = if pl.rolled_up {
                BOX_HEADER_HEIGHT_DIP
            } else {
                pl.rect_dip.height.max(BOX_HEADER_HEIGHT_DIP)
            };
            let entry = self.boxes.entry(dbox.id).or_insert_with(|| {
                BoxAnimState::from_placement(
                    pl,
                    dbox.opacity,
                    dbox.away_opacity,
                    boxes_visible,
                    !instant_mode && vis,
                )
            });
            entry.target_active_opacity = dbox.opacity;
            entry.target_away_opacity = dbox.away_opacity;
            entry.target_rolled_up = pl.rolled_up;
            entry.target_visible = vis;
            entry.open_opacity.retarget(if vis { 1.0 } else { 0.0 });
            entry.height_spring.retarget(h_target);
            entry.rect_x.retarget(pl.rect_dip.x);
            entry.rect_y.retarget(pl.rect_dip.y);
            entry.rect_w.retarget(pl.rect_dip.width);
            entry.rect_h.retarget(pl.rect_dip.height);
            sync_cursor_opacity(
                entry,
                dbox.opacity,
                dbox.away_opacity,
                effective_fade_secs(motion, os_reduce),
            );
            if instant_mode {
                entry.snap_all();
                entry.drag_snap_pending = false;
            } else if should_cross_fade(motion, os_reduce) || entry.drag_snap_pending {
                entry.snap_geometry();
                entry.drag_snap_pending = false;
            }
        }
    }

    /// Snaps geometry springs for `box_id` so interactive move/resize drags track 1:1.
    pub fn snap_geometry_for(&mut self, box_id: BoxId) {
        if let Some(st) = self.boxes.get_mut(&box_id) {
            st.snap_geometry();
            st.drag_snap_pending = true;
        }
    }

    /// Notifies that the pointer entered `box_id` (cancels fade delay, expands hover-peek).
    pub fn on_pointer_enter(&mut self, box_id: BoxId, motion: &MotionConfig, os_reduce: bool) {
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return;
        };
        st.pointer_inside = true;
        st.faded_away = false;
        st.away_deadline = None;
        let dur = effective_fade_secs(motion, os_reduce);
        st.cursor_opacity
            .start_or_retarget(st.target_active_opacity, dur, Easing::EaseOutCubic);
        if st.target_rolled_up {
            let peek_h = st.rect_h.target.clamp(BOX_HEADER_HEIGHT_DIP, 220.0);
            st.height_spring.retarget(peek_h);
            if should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce) {
                st.height_spring.snap();
            }
        }
    }

    /// Notifies that the pointer left `box_id` (arms `away_deadline` if enabled and not held open).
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
        let Some(st) = self.boxes.get_mut(&box_id) else {
            return;
        };
        st.pointer_inside = false;
        st.hover_item = None;
        if st.target_rolled_up && !hold_open {
            st.height_spring.retarget(BOX_HEADER_HEIGHT_DIP);
            if should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce) {
                st.height_spring.snap();
            }
        }
        if fade_enabled && !hold_open {
            st.away_deadline = Some(now + Duration::from_millis(u64::from(delay_ms)));
        } else {
            st.away_deadline = None;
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

        for (&box_id, st) in &mut self.boxes {
            if let Some(dl) = st.away_deadline {
                if now >= dl {
                    st.away_deadline = None;
                    st.faded_away = true;
                    st.cursor_opacity.start_or_retarget(
                        st.target_away_opacity,
                        fade_dur,
                        Easing::EaseOutCubic,
                    );
                    dirty_boxes.push(box_id);
                } else {
                    next_deadline = Some(next_deadline.map_or(dl, |cur| cur.min(dl)));
                }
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

        let snap_all = should_snap_all(motion, os.reduce_animations);
        let snap_geom = should_cross_fade(motion, os.reduce_animations);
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

    /// Returns the earliest armed cursor-away fade deadline, if any.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.boxes.values().filter_map(|s| s.away_deadline).min()
    }

    /// Returns the current interpolated snapshot for `box_id`.
    #[must_use]
    pub fn snapshot(&self, box_id: BoxId) -> Option<BoxAnimSnapshot> {
        let st = self.boxes.get(&box_id)?;
        let exp_h = st.rect_h.value.max(BOX_HEADER_HEIGHT_DIP);
        let open_opacity = st.open_opacity.value.clamp(0.0, 1.0);
        let backdrop_opacity = st.target_active_opacity.clamp(0.0, 1.0);
        let fade_ratio = if backdrop_opacity > 1e-4 {
            (st.cursor_opacity.value() / backdrop_opacity).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(BoxAnimSnapshot {
            x: st.rect_x.value,
            y: st.rect_y.value,
            width: st.rect_w.value.max(160.0),
            expanded_height: exp_h,
            animated_height: st.height_spring.value.clamp(BOX_HEADER_HEIGHT_DIP, exp_h),
            surface_opacity: (st.open_opacity.value * st.cursor_opacity.value()).clamp(0.0, 1.0),
            open_opacity,
            backdrop_opacity,
            visual_opacity: (open_opacity * fade_ratio).clamp(0.0, 1.0),
            tab_switch_progress: st.tab_switch.value().clamp(0.0, 1.0),
            pointer_inside: st.pointer_inside,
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

fn sync_cursor_opacity(
    entry: &mut BoxAnimState,
    active_opacity: f32,
    away_opacity: f32,
    fade_dur: f32,
) {
    let target = if !entry.pointer_inside && entry.faded_away {
        away_opacity
    } else {
        active_opacity
    };
    if (entry.cursor_opacity.to - target).abs() > 1e-4 {
        entry
            .cursor_opacity
            .start_or_retarget(target, fade_dur, Easing::EaseOutCubic);
    }
}

#[cfg(test)]
#[path = "box_anim_tests.rs"]
mod tests;
