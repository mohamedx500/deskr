//! Per-box spring/tween state struct used by [`super::box_anim::BoxAnimRegistry`].

use std::time::Instant;

use deskr_anim::{Easing, SpringParams, SpringState, TweenState};
use deskr_core::{
    BoxPlacement, DesktopBox, ItemId, MotionConfig, ReduceMotionMode, SpringSpec, TitleVisibility,
};
use deskr_ui_kit::{BOX_HEADER_HEIGHT_DIP, effective_header_height};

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
    pub(crate) rollup_deadline: Option<Instant>,
    pub(crate) hover_item: Option<(ItemId, TweenState)>,
    pub(crate) pointer_inside: bool,
    pub(crate) hold_open: bool,
    pub(crate) faded_away: bool,
    pub(crate) drag_snap_pending: bool,
    pub(crate) target_active_opacity: f32,
    pub(crate) target_away_opacity: f32,
    pub(crate) header_height_dip: f32,
    pub(crate) target_rolled_up: bool,
    pub(crate) auto_rollup: bool,
    pub(crate) auto_rolled_up: bool,
    pub(crate) target_visible: bool,
}

impl BoxAnimState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_placement(
        pl: &BoxPlacement,
        active_opacity: f32,
        away_opacity: f32,
        header_height_dip: f32,
        auto_rollup: bool,
        boxes_visible: bool,
        start_hidden: bool,
    ) -> Self {
        let vis = boxes_visible && pl.visible;
        let open_init = if start_hidden || !vis { 0.0 } else { 1.0 };
        let open_target = if vis { 1.0 } else { 0.0 };
        let hdr = header_height_dip.max(BOX_HEADER_HEIGHT_DIP);
        let h_target = if pl.rolled_up || auto_rollup {
            hdr
        } else {
            pl.rect_dip.height.max(hdr)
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
            rollup_deadline: None,
            hover_item: None,
            pointer_inside: false,
            hold_open: false,
            faded_away: false,
            drag_snap_pending: false,
            target_active_opacity: active_opacity,
            target_away_opacity: away_opacity,
            header_height_dip: hdr,
            target_rolled_up: pl.rolled_up,
            auto_rollup,
            auto_rolled_up: auto_rollup,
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
        let expanding_on_hover = (self.target_rolled_up || self.auto_rollup)
            && !self.auto_rolled_up
            && (self.pointer_inside || self.hold_open);
        let hp = if expanding_on_hover {
            to_params(motion.springs.hover_peek)
        } else if self.auto_rollup && self.auto_rolled_up {
            let stiffness = (motion.springs.hover_peek.stiffness * 1.4).min(2000.0);
            let damping = (2.0 * stiffness.sqrt() * 0.94).min(200.0);
            SpringParams { stiffness, damping }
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

    pub(crate) fn sync_from_doc(
        &mut self,
        dbox: &DesktopBox,
        pl: &BoxPlacement,
        hdr_h: f32,
        vis: bool,
        prefs: &BoxSyncPrefs<'_>,
    ) {
        self.sync_auto_rollup_flag(dbox.auto_rollup);
        let h_target = self.resolve_height_target(pl, hdr_h);
        self.target_active_opacity = dbox.opacity;
        self.target_away_opacity = dbox.away_opacity;
        self.header_height_dip = hdr_h;
        self.target_rolled_up = pl.rolled_up;
        self.target_visible = vis;
        if !prefs.cursor_away_fade_enabled {
            self.away_deadline = None;
            self.faded_away = false;
        }
        self.open_opacity.retarget(if vis { 1.0 } else { 0.0 });
        self.height_spring.retarget(h_target);
        self.rect_x.retarget(pl.rect_dip.x);
        self.rect_y.retarget(pl.rect_dip.y);
        self.rect_w.retarget(pl.rect_dip.width);
        self.rect_h.retarget(pl.rect_dip.height);
        self.sync_cursor_opacity(
            dbox.opacity,
            dbox.away_opacity,
            effective_fade_secs(prefs.motion, prefs.os_reduce),
        );
        if prefs.instant_mode {
            self.snap_all();
            self.drag_snap_pending = false;
        } else if should_cross_fade(prefs.motion, prefs.os_reduce) || self.drag_snap_pending {
            self.snap_geometry();
            self.drag_snap_pending = false;
        }
    }

    fn sync_auto_rollup_flag(&mut self, next_auto: bool) {
        let prev_auto = self.auto_rollup;
        self.auto_rollup = next_auto;
        if !prev_auto && next_auto {
            self.rollup_deadline = None;
            self.auto_rolled_up = !self.pointer_inside && !self.hold_open;
        } else if prev_auto && !next_auto {
            self.rollup_deadline = None;
            self.auto_rolled_up = false;
        }
    }

    fn resolve_height_target(&self, pl: &BoxPlacement, hdr_h: f32) -> f32 {
        let exp_h = pl.rect_dip.height.max(hdr_h);
        if pl.rolled_up {
            if self.pointer_inside || self.hold_open {
                exp_h.clamp(hdr_h, 220.0)
            } else {
                hdr_h
            }
        } else if self.auto_rollup && self.auto_rolled_up {
            hdr_h
        } else {
            exp_h
        }
    }

    pub(crate) fn apply_pointer_enter(&mut self, motion: &MotionConfig, os_reduce: bool) {
        self.pointer_inside = true;
        self.faded_away = false;
        self.away_deadline = None;
        self.rollup_deadline = None;
        let dur = effective_fade_secs(motion, os_reduce);
        self.cursor_opacity.start_or_retarget(
            self.target_active_opacity,
            dur,
            Easing::EaseOutCubic,
        );
        let snap = should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce);
        if self.auto_rollup {
            self.auto_rolled_up = false;
            self.height_spring
                .retarget(self.rect_h.target.max(self.header_height_dip));
            if snap {
                self.height_spring.snap();
            }
        } else if self.target_rolled_up {
            let peek_h = self.rect_h.target.clamp(self.header_height_dip, 220.0);
            self.height_spring.retarget(peek_h);
            if snap {
                self.height_spring.snap();
            }
        }
    }

    pub(crate) fn apply_hold_open(
        &mut self,
        hold_open: bool,
        now: Instant,
        delay_ms: u64,
        motion: &MotionConfig,
        os_reduce: bool,
    ) -> bool {
        self.hold_open = hold_open;
        if !self.auto_rollup {
            return false;
        }
        if self.pointer_inside || hold_open {
            self.rollup_deadline = None;
            if self.auto_rolled_up {
                self.auto_rolled_up = false;
                self.height_spring
                    .retarget(self.rect_h.target.max(self.header_height_dip));
                if should_snap_all(motion, os_reduce) || should_cross_fade(motion, os_reduce) {
                    self.height_spring.snap();
                }
                return true;
            }
        } else if !self.auto_rolled_up && self.rollup_deadline.is_none() {
            self.rollup_deadline = Some(now + std::time::Duration::from_millis(delay_ms));
        }
        false
    }

    pub(crate) fn step_deadlines(
        &mut self,
        now: Instant,
        fade_dur: f32,
        snap_height: bool,
        next_deadline: &mut Option<Instant>,
    ) -> bool {
        let mut changed = false;
        if let Some(dl) = self.away_deadline {
            if now >= dl {
                self.away_deadline = None;
                self.faded_away = true;
                self.cursor_opacity.start_or_retarget(
                    self.target_away_opacity,
                    fade_dur,
                    Easing::EaseOutCubic,
                );
                changed = true;
            } else {
                *next_deadline = Some(next_deadline.map_or(dl, |cur| cur.min(dl)));
            }
        }
        if let Some(dl) = self.rollup_deadline {
            if now >= dl {
                self.rollup_deadline = None;
                if self.auto_rollup && !self.pointer_inside && !self.hold_open {
                    self.auto_rolled_up = true;
                    self.height_spring.retarget(self.header_height_dip);
                    if snap_height {
                        self.height_spring.snap();
                    }
                    changed = true;
                }
            } else {
                *next_deadline = Some(next_deadline.map_or(dl, |cur| cur.min(dl)));
            }
        }
        changed
    }

    pub(crate) fn sync_cursor_opacity(
        &mut self,
        active_opacity: f32,
        away_opacity: f32,
        fade_dur: f32,
    ) {
        let target = if !self.pointer_inside && self.faded_away {
            away_opacity
        } else {
            active_opacity
        };
        if (self.cursor_opacity.to - target).abs() > 1e-4 {
            self.cursor_opacity
                .start_or_retarget(target, fade_dur, Easing::EaseOutCubic);
        }
    }
}

pub(crate) struct BoxSyncPrefs<'a> {
    pub(crate) motion: &'a MotionConfig,
    pub(crate) os_reduce: bool,
    pub(crate) instant_mode: bool,
    pub(crate) cursor_away_fade_enabled: bool,
}

pub(crate) fn box_header_height_dip(
    dbox: &DesktopBox,
    default_title_font_size_dip: f32,
    text_scale: f32,
) -> f32 {
    if dbox.title_visibility == TitleVisibility::InTabMode {
        BOX_HEADER_HEIGHT_DIP
    } else {
        effective_header_height(
            dbox.title_font_size_dip
                .unwrap_or(default_title_font_size_dip),
            text_scale,
        )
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
