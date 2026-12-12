//! Interruptible per-box animation coordinator (`motion.toml` springs, reflow, hover-peek, fade).

use std::collections::BTreeMap;
use std::time::Instant;

use deskr_anim::MotionClock;
use deskr_core::{BoxId, BoxPlacement, ItemId, MotionConfig, WorkspaceState};
use deskr_platform::OsVisualPreferences;
use deskr_ui_kit::BOX_HEADER_HEIGHT_DIP;

use crate::box_anim_state::{
    BoxAnimState, BoxSyncPrefs, box_header_height_dip, effective_fade_secs, should_cross_fade,
    should_snap_all,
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
    pub(crate) boxes: BTreeMap<BoxId, BoxAnimState>,
    clock: MotionClock,
}

impl BoxAnimRegistry {
    /// Synchronizes tracked boxes with `workspace` and `placements` using default fade/font settings.
    pub fn sync_workspace(
        &mut self,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        boxes_visible: bool,
        motion: &MotionConfig,
        os_reduce: bool,
    ) {
        self.sync_workspace_with_prefs(
            workspace,
            placements,
            boxes_visible,
            motion,
            os_reduce,
            true,
            13.0,
            1.0,
        );
    }

    /// Synchronizes tracked boxes with `workspace`, `placements`, cursor-away fade flag, and font scale.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_workspace_with_prefs(
        &mut self,
        workspace: &WorkspaceState,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        boxes_visible: bool,
        motion: &MotionConfig,
        os_reduce: bool,
        cursor_away_fade_enabled: bool,
        default_title_font_size_dip: f32,
        text_scale: f32,
    ) {
        self.boxes
            .retain(|id, _| workspace.boxes.iter().any(|b| b.id == *id));
        let instant_mode = should_snap_all(motion, os_reduce);
        let prefs = BoxSyncPrefs {
            motion,
            os_reduce,
            instant_mode,
            cursor_away_fade_enabled,
        };
        for dbox in &workspace.boxes {
            let Some(pl) = placements.get(&dbox.id) else {
                continue;
            };
            let hdr_h = box_header_height_dip(dbox, default_title_font_size_dip, text_scale);
            let vis = boxes_visible && pl.visible;
            let entry = self.boxes.entry(dbox.id).or_insert_with(|| {
                BoxAnimState::from_placement(
                    pl,
                    dbox.opacity,
                    dbox.away_opacity,
                    hdr_h,
                    dbox.auto_rollup,
                    boxes_visible,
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
