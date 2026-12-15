//! Per-frame animation stepping, dirty-box rendering, and frame-wait hint scheduling for `HostRenderState`.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, MonitorDescriptor, MotionConfig, dip_to_px,
};
use deskr_features::box_anim::AnimStepResult;
use deskr_features::i18n::LocaleCatalog;
use deskr_host::FrameWaitHint;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{DesignTokens, LayoutDirection, RendererBackend};

use super::{HostRenderState, to_ui_visual};
use crate::host_dnd::HostDndCoordinator;
use crate::host_input_actions::sync_all_box_hold_open;
use crate::host_render_scene::render_box_entry;
use crate::host_unboxed::HostUnboxedState;

struct FrameEnv<'a> {
    manager: &'a WindowsDesktopManager,
    placements: &'a BTreeMap<BoxId, BoxPlacement>,
    monitors: &'a [MonitorDescriptor],
    doc: &'a DesktopDocument,
    config: &'a Config,
    boxes_visible: bool,
    dnd: &'a HostDndCoordinator,
}

struct PreparedFrame {
    now: Instant,
    step: AnimStepResult,
    dir: LayoutDirection,
    tokens: DesignTokens,
    icons_drained: bool,
}

impl HostRenderState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn step_and_render(
        &mut self,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        surface_ids: &BTreeMap<BoxId, u64>,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        doc: &DesktopDocument,
        config: &Config,
        motion: &MotionConfig,
        boxes_visible: bool,
        dnd: &HostDndCoordinator,
        unboxed: &mut HostUnboxedState,
        unboxed_enabled: bool,
        native_icons_hidden: bool,
        _now_mono: Duration,
    ) -> FrameWaitHint {
        let env = FrameEnv {
            manager,
            placements,
            monitors,
            doc,
            config,
            boxes_visible,
            dnd,
        };
        let prep = self.prepare_frame_step(&env, renderer, motion, unboxed);
        if prep.icons_drained {
            unboxed.mark_dirty();
        }
        let (all_ok, any_dcomp_draw) =
            self.render_dirty_boxes(&env, renderer, surface_ids, &prep.tokens, prep.dir);
        self.dirty_all = false;
        self.dirty_boxes.clear();
        self.move_only_boxes.clear();
        let (unboxed_drew, unboxed_shown) = unboxed.render_if_dirty(
            unboxed_enabled,
            boxes_visible,
            native_icons_hidden,
            manager,
            renderer,
            &mut self.icons,
            &config.themes.personalization.desktop_icon_style,
            &prep.tokens,
            prep.dir,
            &self.catalog.locale,
        );
        self.finalize_frame_and_hint(
            prep,
            doc,
            all_ok,
            any_dcomp_draw,
            unboxed_drew,
            unboxed_shown,
            renderer,
            unboxed,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn finalize_frame_and_hint(
        &mut self,
        prep: PreparedFrame,
        doc: &DesktopDocument,
        all_ok: bool,
        any_dcomp_draw: bool,
        unboxed_drew: bool,
        unboxed_shown: bool,
        renderer: &mut D2dRenderer,
        unboxed: &mut HostUnboxedState,
    ) -> FrameWaitHint {
        if unboxed_shown {
            self.aux_restack_needed = true;
        }
        let batch_ok = !(any_dcomp_draw || unboxed_drew) || renderer.commit_batch().is_ok();
        self.last_render_ok = all_ok && batch_ok;
        let more_uploads = self.icons.take_pending_gpu_uploads();
        if more_uploads {
            for dbox in &doc.state().boxes {
                let has_items = dbox
                    .tabs
                    .iter()
                    .find(|t| t.id == dbox.active_tab)
                    .or_else(|| dbox.tabs.first())
                    .is_some_and(|t| !t.item_ids.is_empty());
                if has_items {
                    self.mark_box_dirty(dbox.id);
                }
            }
            unboxed.mark_dirty();
        }
        let mut next_deadline_ms = prep.step.next_deadline.map(|dl| {
            let rem = dl
                .saturating_duration_since(prep.now)
                .as_millis()
                .min(u32::MAX as u128) as u32;
            if self.anim.has_pending_rollup_deadline() {
                rem.min(16)
            } else {
                rem
            }
        });
        if more_uploads || unboxed.is_warming_up() {
            let cap = if unboxed.is_warming_up() { 8 } else { 16 };
            next_deadline_ms = Some(next_deadline_ms.map_or(cap, |d| d.min(cap)));
        }
        FrameWaitHint {
            anim_active: prep.step.any_active,
            next_deadline_ms,
            refresh_hz: self.visual_prefs.display_refresh_hz,
        }
    }

    fn render_dirty_boxes(
        &mut self,
        env: &FrameEnv<'_>,
        renderer: &mut D2dRenderer,
        surface_ids: &BTreeMap<BoxId, u64>,
        tokens: &DesignTokens,
        dir: LayoutDirection,
    ) -> (bool, bool) {
        let fallback_mon = env
            .monitors
            .iter()
            .find(|m| m.is_primary)
            .or(env.monitors.first());
        let had_dirty =
            self.dirty_all || !self.dirty_boxes.is_empty() || !self.move_only_boxes.is_empty();
        let mut all_ok = !env.doc.state().boxes.is_empty()
            && env.boxes_visible
            && (had_dirty || self.last_render_ok);
        let mut any_dcomp_draw = false;
        for dbox in &env.doc.state().boxes {
            let needs_draw = if self.dirty_all || self.dirty_boxes.contains(&dbox.id) {
                true
            } else if self.move_only_boxes.contains(&dbox.id) {
                !self.try_move_only_box(env, dbox.id, fallback_mon, tokens)
            } else {
                false
            };
            if needs_draw {
                any_dcomp_draw = true;
                all_ok &= render_box_entry(
                    self,
                    env.manager,
                    renderer,
                    env.dnd,
                    dbox,
                    env.doc,
                    surface_ids,
                    env.placements,
                    env.monitors,
                    fallback_mon,
                    env.config,
                    env.boxes_visible,
                    tokens,
                    dir,
                );
            }
        }
        (all_ok, any_dcomp_draw)
    }

    fn try_move_only_box(
        &mut self,
        env: &FrameEnv<'_>,
        box_id: BoxId,
        fallback_mon: Option<&MonitorDescriptor>,
        tokens: &DesignTokens,
    ) -> bool {
        let Some(snap) = self.anim.snapshot(box_id) else {
            return false;
        };
        let glass_active = env.boxes_visible
            && env.config.appearance.frosted_glass_enabled
            && tokens.allow_transparency
            && !tokens.high_contrast
            && snap.backdrop_opacity < 0.99;
        if glass_active {
            return false;
        }
        let mon = env
            .placements
            .get(&box_id)
            .and_then(|p| env.monitors.iter().find(|m| m.stable_id == p.monitor_id))
            .or(fallback_mon);
        let dpi = mon.map_or(96, |m| m.dpi.max(96));
        let px_w = dip_to_px(snap.width, dpi).max(160);
        let px_h = dip_to_px(snap.expanded_height, dpi).max(36);
        let Some((_, _, ow, oh, odpi)) = self.last_px_rects.get(&box_id).copied() else {
            return false;
        };
        if ow != px_w || oh != px_h || odpi != dpi {
            return false;
        }
        let (px_x, px_y) = if crate::host_adapter::is_headless_test_desktop() {
            (-32_000, -32_000)
        } else {
            let ox = mon.map_or(0, |m| m.work_area_px.x);
            let oy = mon.map_or(0, |m| m.work_area_px.y);
            (ox + dip_to_px(snap.x, dpi), oy + dip_to_px(snap.y, dpi))
        };
        if self.last_px_rects.get(&box_id) != Some(&(px_x, px_y, px_w, px_h, dpi)) {
            let _ = env.manager.move_origin_px(box_id, px_x, px_y);
            self.last_px_rects
                .insert(box_id, (px_x, px_y, px_w, px_h, dpi));
        }
        true
    }

    fn prepare_frame_step(
        &mut self,
        env: &FrameEnv<'_>,
        renderer: &mut D2dRenderer,
        motion: &MotionConfig,
        unboxed: &HostUnboxedState,
    ) -> PreparedFrame {
        if self.catalog.locale != env.config.general.locale {
            self.catalog = LocaleCatalog::for_locale(&env.config.general.locale);
            self.dirty_all = true;
        }
        let drain_budget = if unboxed.is_warming_up() { 64 } else { 16 };
        let drained_sources = self.icons.drain_completed_sources(drain_budget, renderer);
        let icons_drained = !drained_sources.is_empty();
        if self.preblur_cache.drain_completed() {
            self.dirty_all = true;
        } else if icons_drained && !self.dirty_all {
            self.mark_boxes_matching_icon_sources(env.doc, &drained_sources);
        }
        let now = Instant::now();
        let dir = self.catalog.direction();
        let tokens = DesignTokens::resolve(
            &env.config.appearance,
            &to_ui_visual(&self.visual_prefs),
            &self.os_build,
            dir == LayoutDirection::Rtl,
        );
        if tokens != self.last_tokens {
            self.dirty_all = true;
            self.last_tokens = tokens.clone();
        }
        let step = self.step_animations_and_dirty_flags(env, motion, unboxed, &tokens, now);
        self.release_idle_glass_if_unused(env, renderer, &tokens);
        PreparedFrame {
            now,
            step,
            dir,
            tokens,
            icons_drained,
        }
    }

    fn step_animations_and_dirty_flags(
        &mut self,
        env: &FrameEnv<'_>,
        motion: &MotionConfig,
        unboxed: &HostUnboxedState,
        tokens: &DesignTokens,
        now: Instant,
    ) -> AnimStepResult {
        self.anim.sync_workspace_with_prefs(
            env.doc.state(),
            env.placements,
            env.boxes_visible,
            motion,
            self.visual_prefs.reduce_animations,
            env.config.boxes.cursor_away_fade_enabled,
            env.config.appearance.title_font_size_dip,
            tokens.text_scale,
        );
        sync_all_box_hold_open(
            self,
            env.doc,
            env.placements,
            env.monitors,
            env.boxes_visible,
            env.dnd,
            unboxed,
            now,
            motion,
        );
        crate::host_input_actions::reconcile_pending_auto_rollups(self, env.manager, env.doc, now);
        let step = self.anim.step(now, motion, &self.visual_prefs);
        for id in &step.dirty_boxes {
            self.dirty_boxes.insert(*id);
        }
        for dbox in &env.doc.state().boxes {
            if !self.last_px_rects.contains_key(&dbox.id) {
                self.dirty_boxes.insert(dbox.id);
            }
        }
        step
    }

    fn release_idle_glass_if_unused(
        &mut self,
        env: &FrameEnv<'_>,
        renderer: &mut D2dRenderer,
        tokens: &DesignTokens,
    ) {
        let any_glass_box = env.boxes_visible
            && env.config.appearance.frosted_glass_enabled
            && tokens.allow_transparency
            && !tokens.high_contrast
            && env.doc.state().boxes.iter().any(|b| {
                self.anim
                    .snapshot(b.id)
                    .is_some_and(|s| s.backdrop_opacity < 0.99)
            });
        if !any_glass_box {
            self.preblur_cache.release_gpu_resources(renderer);
        }
    }

    pub(crate) fn mark_boxes_matching_icon_sources(
        &mut self,
        doc: &DesktopDocument,
        sources: &[deskr_core::IconSourceKey],
    ) {
        let state = doc.state();
        for dbox in &state.boxes {
            let Some(tab) = dbox
                .tabs
                .iter()
                .find(|t| t.id == dbox.active_tab)
                .or_else(|| dbox.tabs.first())
            else {
                continue;
            };
            let matches = tab.item_ids.iter().any(|id| {
                state
                    .items
                    .get(id)
                    .is_some_and(|it| sources.contains(&it.source))
            });
            if matches {
                self.mark_box_dirty(dbox.id);
            }
        }
    }
}
