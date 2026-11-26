//! Per-box spring/tween state struct used by [`super::box_anim::BoxAnimRegistry`].

use std::time::Instant;

use deskr_anim::{SpringParams, SpringState, TweenState};
use deskr_core::{BoxPlacement, ItemId, MotionConfig, ReduceMotionMode, SpringSpec};
use deskr_ui_kit::BOX_HEADER_HEIGHT_DIP;

#[derive(Debug, Clone)]
pub(crate) struct BoxAnimState {
    pub(crate) open_opacity: SpringState,
    pub(crate) height_spring: SpringState,
    pub(crate) rect_x: SpringState,
    pub(crate) rect_y: SpringState,
    pub(crate) rect_w: SpringState,
    pub(crate) rect_h: SpringState,
    pub(crate) tab_switch: TweenState,
    pub(crate) cursor_opacity: TweenState,
    pub(crate) away_deadline: Option<Instant>,
    pub(crate) hover_item: Option<(ItemId, TweenState)>,
    pub(crate) pointer_inside: bool,
    pub(crate) faded_away: bool,
    pub(crate) drag_snap_pending: bool,
    pub(crate) target_active_opacity: f32,
    pub(crate) target_away_opacity: f32,
    pub(crate) target_rolled_up: bool,
    pub(crate) target_visible: bool,
}

impl BoxAnimState {
    pub(crate) fn from_placement(
        pl: &BoxPlacement,
        active_opacity: f32,
        away_opacity: f32,
        boxes_visible: bool,
        start_hidden: bool,
    ) -> Self {
        let vis = boxes_visible && pl.visible;
        let open_init = if start_hidden || !vis { 0.0 } else { 1.0 };
        let open_target = if vis { 1.0 } else { 0.0 };
        let h_target = if pl.rolled_up {
            BOX_HEADER_HEIGHT_DIP
        } else {
            pl.rect_dip.height.max(BOX_HEADER_HEIGHT_DIP)
        };
        let mut open_opacity = SpringState::settled(open_init);
        open_opacity.retarget(open_target);
        Self {
            open_opacity,
            height_spring: SpringState::settled(h_target),
            rect_x: SpringState::settled(pl.rect_dip.x),
            rect_y: SpringState::settled(pl.rect_dip.y),
            rect_w: SpringState::settled(pl.rect_dip.width),
            rect_h: SpringState::settled(pl.rect_dip.height),
            tab_switch: TweenState::settled(1.0),
            cursor_opacity: TweenState::settled(active_opacity),
            away_deadline: None,
            hover_item: None,
            pointer_inside: false,
            faded_away: false,
            drag_snap_pending: false,
            target_active_opacity: active_opacity,
            target_away_opacity: away_opacity,
            target_rolled_up: pl.rolled_up,
            target_visible: vis,
        }
    }

    pub(crate) fn snap_all(&mut self) {
        self.open_opacity.snap();
        self.height_spring.snap();
        self.rect_x.snap();
        self.rect_y.snap();
        self.rect_w.snap();
        self.rect_h.snap();
        self.tab_switch.snap();
        self.cursor_opacity.snap();
        if let Some((_, ref mut tw)) = self.hover_item {
            tw.snap();
        }
    }

    pub(crate) fn snap_geometry(&mut self) {
        self.height_spring.snap();
        self.rect_x.snap();
        self.rect_y.snap();
        self.rect_w.snap();
        self.rect_h.snap();
    }

    pub(crate) fn has_active(&self) -> bool {
        !self.open_opacity.is_settled(1e-3)
            || !self.height_spring.is_settled(0.25)
            || !self.rect_x.is_settled(0.25)
            || !self.rect_y.is_settled(0.25)
            || !self.rect_w.is_settled(0.25)
            || !self.rect_h.is_settled(0.25)
            || !self.tab_switch.is_settled()
            || !self.cursor_opacity.is_settled()
            || self
                .hover_item
                .as_ref()
                .is_some_and(|(_, tw)| !tw.is_settled())
    }

    pub(crate) fn step_active(
        &mut self,
        dt: f32,
        motion: &MotionConfig,
        snap_all: bool,
        snap_geom: bool,
    ) {
        if snap_all {
            self.snap_all();
            return;
        }
        let _ = self
            .open_opacity
            .step_clamped(to_params(motion.springs.box_open_close), dt);
        let _ = self.tab_switch.step(dt);
        let _ = self.cursor_opacity.step(dt);
        if let Some((_, ref mut tw)) = self.hover_item {
            let _ = tw.step(dt);
        }
        if snap_geom {
            self.snap_geometry();
            return;
        }
        let hp = if self.target_rolled_up && self.pointer_inside {
            to_params(motion.springs.hover_peek)
        } else {
            to_params(motion.springs.box_rollup)
        };
        let rp = to_params(motion.springs.box_resize_reflow);
        let _ = self.height_spring.step_clamped(hp, dt);
        let _ = self.rect_x.step_clamped(rp, dt);
        let _ = self.rect_y.step_clamped(rp, dt);
        let _ = self.rect_w.step_clamped(rp, dt);
        let _ = self.rect_h.step_clamped(rp, dt);
    }
}

pub(crate) const fn to_params(spec: SpringSpec) -> SpringParams {
    SpringParams {
        stiffness: spec.stiffness,
        damping: spec.damping,
    }
}

pub(crate) fn secs(ms: u16) -> f32 {
    f32::from(ms) / 1000.0
}

pub(crate) fn should_snap_all(motion: &MotionConfig, os_reduce: bool) -> bool {
    motion.respect_reduce_motion
        && os_reduce
        && motion.reduce_motion_mode == ReduceMotionMode::Instant
}

pub(crate) fn should_cross_fade(motion: &MotionConfig, os_reduce: bool) -> bool {
    motion.respect_reduce_motion
        && os_reduce
        && motion.reduce_motion_mode == ReduceMotionMode::CrossFade
}

pub(crate) fn effective_fade_secs(motion: &MotionConfig, os_reduce: bool) -> f32 {
    if should_snap_all(motion, os_reduce) {
        0.0
    } else if should_cross_fade(motion, os_reduce) {
        secs(motion.transitions.cross_fade_ms)
    } else {
        secs(motion.transitions.fade_ms)
    }
}
