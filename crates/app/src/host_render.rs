//! Live animation, lazy icon viewport, RTL scene builder, and DComp batch submission for `--host`.
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, ItemId, MonitorDescriptor, MotionConfig,
    dip_to_px,
};
use deskr_features::box_anim::BoxAnimRegistry;
use deskr_features::box_interaction::BoxInteractionMap;
use deskr_features::i18n::LocaleCatalog;
use deskr_features::icon_cache::IconCacheConfig;
use deskr_features::icon_viewport::IconViewportCoordinator;
use deskr_features::store::RedbStore;
use deskr_features::wallpaper_blur::{PreblurJobLauncher, WallpaperBackdropCache};
use deskr_host::FrameWaitHint;
use deskr_platform::{OsVisualPreferences, PlatformError, VisualPreferencesProvider};
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::visual_prefs::WindowsVisualPreferencesProvider;
use deskr_platform_windows::wallpaper_query::WindowsWallpaperQuery;
use deskr_platform_windows::wic_preblur::WindowsPreblurCodec;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BoxHitMap, DesignTokens, FrameScene, LayoutDirection, OsVisualSnapshot, RendererBackend,
};

use crate::host_dnd::HostDndCoordinator;
use crate::host_input_actions::sync_all_box_hold_open;
use crate::host_item_drag::ActiveBoxItemDrag;
use crate::host_render_scene::render_box_entry;
use crate::host_unboxed::HostUnboxedState;

struct WindowsPreblurLauncher;

impl PreblurJobLauncher for WindowsPreblurLauncher {
    fn run_preblur_job(&self, manifest_path: &Path) -> Result<(), PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::OperationFailed(format!("current_exe: {e}")))?;
        let job_arg = format!("preblur:{}", manifest_path.display());
        let child = spawn_on_default_desktop(&exe, &["--worker", "--job", &job_arg])?;
        let code = match child.wait_timeout(8_000)? {
            Some(c) => c,
            None => {
                let _ = child.terminate(1);
                return Err(PlatformError::OperationFailed(
                    "preblur worker timed out after 8000ms".into(),
                ));
            }
        };
        if code == 0 {
            Ok(())
        } else {
            Err(PlatformError::OperationFailed(format!(
                "preblur worker exited with status {code}"
            )))
        }
    }
}

pub(crate) struct HostRenderState {
    pub(crate) anim: BoxAnimRegistry,
    pub(crate) icons: IconViewportCoordinator,
    pub(crate) preblur_cache: WallpaperBackdropCache,
    pub(crate) wallpaper_query: WindowsWallpaperQuery,
    pub(crate) preblur_codec: WindowsPreblurCodec,
    pub(crate) last_frosted_glass: bool,
    pub(crate) interactions: BoxInteractionMap,
    pub(crate) visual_prefs: OsVisualPreferences,
    pub(crate) os_build: String,
    pub(crate) catalog: LocaleCatalog,
    pub(crate) scenes: BTreeMap<BoxId, FrameScene>,
    pub(crate) hit_maps: BTreeMap<BoxId, BoxHitMap>,
    pub(crate) dirty_boxes: BTreeSet<BoxId>,
    pub(crate) move_only_boxes: BTreeSet<BoxId>,
    pub(crate) dirty_all: bool,
    pub(crate) last_px_rects: BTreeMap<BoxId, (i32, i32, i32, i32, u32)>,
    pub(crate) last_focused_box: Option<BoxId>,
    pub(crate) raise_box_request: Option<BoxId>,
    pub(crate) active_item_drag: Option<ActiveBoxItemDrag>,
    pub(crate) menu_open_box: Option<BoxId>,
    pub(crate) workspace_changed: bool,
    pub(crate) visibility_restack_needed: bool,
    pub(crate) filter_buf: Vec<ItemId>,
    pub(crate) last_render_ok: bool,
}

impl HostRenderState {
    pub(crate) fn new(
        config: &Config,
        preblur_cache_dir: PathBuf,
        os_build: String,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let visual_prefs = WindowsVisualPreferencesProvider.read_visual_preferences();
        let cache_cfg = IconCacheConfig {
            max_entries: config.performance.icon_cache_max_entries,
            max_bytes: config.performance.icon_cache_max_bytes,
            max_gpu_entries: config.performance.gpu_bitmap_budget,
            ..IconCacheConfig::default()
        };
        Self {
            anim: BoxAnimRegistry::default(),
            icons: IconViewportCoordinator::new(Arc::new(WindowsIconProvider), cache_cfg, 2, wakeup.clone()),
            preblur_cache: WallpaperBackdropCache::new(preblur_cache_dir, Some(Arc::new(WindowsPreblurLauncher)), wakeup),
            wallpaper_query: WindowsWallpaperQuery,
            preblur_codec: WindowsPreblurCodec,
            last_frosted_glass: config.appearance.frosted_glass_enabled,
            interactions: BoxInteractionMap::new(),
            visual_prefs,
            os_build,
            catalog: LocaleCatalog::for_locale(&config.general.locale),
            scenes: BTreeMap::new(),
            hit_maps: BTreeMap::new(),
            dirty_boxes: BTreeSet::new(),
            move_only_boxes: BTreeSet::new(),
            dirty_all: true,
            last_px_rects: BTreeMap::new(),
            last_focused_box: None,
            raise_box_request: None,
            active_item_drag: None,
            menu_open_box: None,
            workspace_changed: false,
            visibility_restack_needed: false,
            filter_buf: Vec::new(),
            last_render_ok: false,
        }
    }

    pub(crate) fn refresh_visual_prefs(&mut self, locale: &str) {
        self.visual_prefs = WindowsVisualPreferencesProvider.read_visual_preferences();
        self.catalog = LocaleCatalog::for_locale(locale);
        self.dirty_all = true;
    }

    pub(crate) fn mark_box_dirty(&mut self, box_id: BoxId) {
        self.move_only_boxes.remove(&box_id);
        self.dirty_boxes.insert(box_id);
    }

    pub(crate) fn mark_box_moved(&mut self, box_id: BoxId) {
        if !self.dirty_all && !self.dirty_boxes.contains(&box_id) {
            self.move_only_boxes.insert(box_id);
        }
    }

    pub(crate) fn mark_all_dirty(&mut self) {
        self.move_only_boxes.clear();
        self.dirty_all = true;
    }

    pub(crate) fn sync_icon_index(&self, store: &RedbStore, now_epoch_secs: u64, cap: usize) {
        let entries = self.icons.export_index_entries(now_epoch_secs);
        let _ = store.sync_icon_index_bounded(&entries, cap);
    }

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
        _now_mono: Duration,
    ) -> FrameWaitHint {
        let (now, step, dir, tokens, icons_drained) = self.prepare_frame_step(
            manager, renderer, placements, monitors, doc, config, motion, boxes_visible, dnd, unboxed,
        );
        if icons_drained {
            unboxed.mark_dirty();
        }
        let (all_ok, any_dcomp_draw) = self.render_dirty_boxes(
            manager, renderer, surface_ids, placements, monitors, doc, config, boxes_visible, dnd,
            &tokens, dir,
        );
        self.dirty_all = false;
        self.dirty_boxes.clear();
        self.move_only_boxes.clear();
        let (unboxed_drew, unboxed_shown) = unboxed.render_if_dirty(
            unboxed_enabled, boxes_visible, manager, renderer, &mut self.icons,
            &config.themes.personalization.desktop_icon_style, &tokens, dir, &self.catalog.locale,
        );
        if unboxed_shown { self.visibility_restack_needed = true; }
        let batch_ok = !(any_dcomp_draw || unboxed_drew) || renderer.commit_batch().is_ok();
        self.last_render_ok = all_ok && batch_ok;
        let more_uploads = self.icons.take_pending_gpu_uploads();
        if more_uploads {
            self.dirty_all = true;
            unboxed.mark_dirty();
        }
        let mut next_deadline_ms = step.next_deadline.map(|dl| {
            let rem = dl.saturating_duration_since(now).as_millis().min(u32::MAX as u128) as u32;
            if self.anim.has_pending_rollup_deadline() { rem.min(16) } else { rem }
        });
        if more_uploads {
            next_deadline_ms = Some(next_deadline_ms.map_or(16, |d| d.min(16)));
        }
        FrameWaitHint {
            anim_active: step.any_active,
            next_deadline_ms,
            refresh_hz: self.visual_prefs.display_refresh_hz,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_dirty_boxes(
        &mut self,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        surface_ids: &BTreeMap<BoxId, u64>,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        doc: &DesktopDocument,
        config: &Config,
        boxes_visible: bool,
        dnd: &HostDndCoordinator,
        tokens: &DesignTokens,
        dir: LayoutDirection,
    ) -> (bool, bool) {
        let fallback_mon = monitors.iter().find(|m| m.is_primary).or(monitors.first());
        let had_dirty =
            self.dirty_all || !self.dirty_boxes.is_empty() || !self.move_only_boxes.is_empty();
        let mut all_ok =
            !doc.state().boxes.is_empty() && boxes_visible && (had_dirty || self.last_render_ok);
        let mut any_dcomp_draw = false;
        for dbox in &doc.state().boxes {
            let full_dirty = self.dirty_all || self.dirty_boxes.contains(&dbox.id);
            if !full_dirty {
                if self.move_only_boxes.contains(&dbox.id)
                    && !self.try_move_only_box(
                        manager, dbox.id, placements, monitors, fallback_mon, config,
                        boxes_visible, tokens,
                    )
                {
                    any_dcomp_draw = true;
                    all_ok &= render_box_entry(
                        self, manager, renderer, dnd, dbox, doc, surface_ids, placements, monitors,
                        fallback_mon, config, boxes_visible, tokens, dir,
                    );
                }
                continue;
            }
            any_dcomp_draw = true;
            all_ok &= render_box_entry(
                self, manager, renderer, dnd, dbox, doc, surface_ids, placements, monitors,
                fallback_mon, config, boxes_visible, tokens, dir,
            );
        }
        (all_ok, any_dcomp_draw)
    }

    #[allow(clippy::too_many_arguments)]
    fn try_move_only_box(
        &mut self,
        manager: &WindowsDesktopManager,
        box_id: BoxId,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        fallback_mon: Option<&MonitorDescriptor>,
        config: &Config,
        boxes_visible: bool,
        tokens: &DesignTokens,
    ) -> bool {
        let Some(snap) = self.anim.snapshot(box_id) else {
            return false;
        };
        let glass_active = boxes_visible
            && config.appearance.frosted_glass_enabled
            && tokens.allow_transparency
            && !tokens.high_contrast
            && snap.backdrop_opacity < 0.99;
        if glass_active {
            return false;
        }
        let mon = placements
            .get(&box_id)
            .and_then(|p| monitors.iter().find(|m| m.stable_id == p.monitor_id))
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
            let _ = manager.move_origin_px(box_id, px_x, px_y);
            self.last_px_rects
                .insert(box_id, (px_x, px_y, px_w, px_h, dpi));
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_frame_step(
        &mut self,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        monitors: &[MonitorDescriptor],
        doc: &DesktopDocument,
        config: &Config,
        motion: &MotionConfig,
        boxes_visible: bool,
        dnd: &HostDndCoordinator,
        unboxed: &HostUnboxedState,
    ) -> (
        Instant,
        deskr_features::box_anim::AnimStepResult,
        LayoutDirection,
        DesignTokens,
        bool,
    ) {
        if self.catalog.locale != config.general.locale {
            self.catalog = LocaleCatalog::for_locale(&config.general.locale);
            self.dirty_all = true;
        }
        let icons_drained = self.icons.drain_completed(16, renderer) > 0;
        if icons_drained || self.preblur_cache.drain_completed() {
            self.dirty_all = true;
        }
        let now = Instant::now();
        let dir = self.catalog.direction();
        let tokens = DesignTokens::resolve(
            &config.appearance, &to_ui_visual(&self.visual_prefs), &self.os_build,
            dir == LayoutDirection::Rtl,
        );
        self.anim.sync_workspace_with_prefs(
            doc.state(), placements, boxes_visible, motion, self.visual_prefs.reduce_animations,
            config.boxes.cursor_away_fade_enabled, config.appearance.title_font_size_dip,
            tokens.text_scale,
        );
        sync_all_box_hold_open(
            self, doc, placements, monitors, boxes_visible, dnd, unboxed, now, motion,
        );
        crate::host_input_actions::reconcile_pending_auto_rollups(self, manager, doc, now);
        let step = self.anim.step(now, motion, &self.visual_prefs);
        for id in &step.dirty_boxes { self.dirty_boxes.insert(*id); }
        for dbox in &doc.state().boxes {
            if !self.last_px_rects.contains_key(&dbox.id) { self.dirty_boxes.insert(dbox.id); }
        }
        self.release_idle_glass_if_unused(renderer, doc, config, boxes_visible, &tokens);
        (now, step, dir, tokens, icons_drained)
    }

    fn release_idle_glass_if_unused(
        &mut self,
        renderer: &mut D2dRenderer,
        doc: &DesktopDocument,
        config: &Config,
        boxes_visible: bool,
        tokens: &DesignTokens,
    ) {
        let any_glass_box = boxes_visible
            && config.appearance.frosted_glass_enabled
            && tokens.allow_transparency
            && !tokens.high_contrast
            && doc.state().boxes.iter().any(|b| self.anim.snapshot(b.id).is_some_and(|s| s.backdrop_opacity < 0.99));
        if !any_glass_box {
            self.preblur_cache.release_gpu_resources(renderer);
        }
    }
}

pub(crate) fn to_ui_visual(os: &OsVisualPreferences) -> OsVisualSnapshot {
    OsVisualSnapshot {
        high_contrast: os.high_contrast,
        dark_mode: os.dark_mode,
        transparency_enabled: os.transparency_enabled,
        accent_rgb: os.accent_rgb,
        hc_bg_rgb: os.hc_bg_rgb,
        hc_text_rgb: os.hc_text_rgb,
        hc_highlight_rgb: os.hc_highlight_rgb,
        text_scale_factor: os.text_scale_factor,
    }
}
