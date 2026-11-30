//! Live animation, lazy icon viewport, RTL scene builder, and DComp batch submission for `--host`.
#![cfg(windows)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use deskr_core::{
    BoxId, BoxPlacement, Config, DesktopDocument, ItemId, MonitorDescriptor, MotionConfig,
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
use crate::host_render_scene::render_box_entry;

struct WindowsPreblurLauncher;

impl PreblurJobLauncher for WindowsPreblurLauncher {
    fn run_preblur_job(&self, manifest_path: &Path) -> Result<(), PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::OperationFailed(format!("current_exe: {e}")))?;
        let job_arg = format!("preblur:{}", manifest_path.display());
        let child = spawn_on_default_desktop(&exe, &["--worker", "--job", &job_arg])?;
        let code = child.wait()?;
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
    pub(crate) dirty_all: bool,
    pub(crate) last_px_rects: BTreeMap<BoxId, (i32, i32, i32, i32, u32)>,
    pub(crate) last_focused_box: Option<BoxId>,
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
            icons: IconViewportCoordinator::new(
                Arc::new(WindowsIconProvider),
                cache_cfg,
                2,
                wakeup.clone(),
            ),
            preblur_cache: WallpaperBackdropCache::new(
                preblur_cache_dir,
                Some(Arc::new(WindowsPreblurLauncher)),
                wakeup,
            ),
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
            dirty_all: true,
            last_px_rects: BTreeMap::new(),
            last_focused_box: None,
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
        self.dirty_boxes.insert(box_id);
    }

    pub(crate) fn mark_all_dirty(&mut self) {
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
        _now_mono: Duration,
    ) -> FrameWaitHint {
        let (now, step, dir, tokens) =
            self.prepare_frame_step(renderer, placements, doc, config, motion, boxes_visible);
        let fallback_mon = monitors.iter().find(|m| m.is_primary).or(monitors.first());
        let had_dirty = self.dirty_all || !self.dirty_boxes.is_empty();
        let mut all_ok =
            !doc.state().boxes.is_empty() && boxes_visible && (had_dirty || self.last_render_ok);
        for dbox in &doc.state().boxes {
            if !self.dirty_all && !self.dirty_boxes.contains(&dbox.id) {
                continue;
            }
            if !render_box_entry(
                self,
                manager,
                renderer,
                dnd,
                dbox,
                doc,
                surface_ids,
                placements,
                monitors,
                fallback_mon,
                config,
                boxes_visible,
                &tokens,
                dir,
            ) {
                all_ok = false;
            }
        }
        self.dirty_all = false;
        self.dirty_boxes.clear();
        let batch_ok = renderer.commit_batch().is_ok();
        self.last_render_ok = all_ok && batch_ok;
        let next_deadline_ms = step.next_deadline.map(|dl| {
            dl.saturating_duration_since(now)
                .as_millis()
                .min(u32::MAX as u128) as u32
        });
        FrameWaitHint {
            anim_active: step.any_active,
            next_deadline_ms,
            refresh_hz: self.visual_prefs.display_refresh_hz,
        }
    }

    fn prepare_frame_step(
        &mut self,
        renderer: &mut D2dRenderer,
        placements: &BTreeMap<BoxId, BoxPlacement>,
        doc: &DesktopDocument,
        config: &Config,
        motion: &MotionConfig,
        boxes_visible: bool,
    ) -> (
        Instant,
        deskr_features::box_anim::AnimStepResult,
        LayoutDirection,
        DesignTokens,
    ) {
        if self.catalog.locale != config.general.locale {
            self.catalog = LocaleCatalog::for_locale(&config.general.locale);
            self.dirty_all = true;
        }
        if self.icons.drain_completed(4, renderer) > 0 {
            self.dirty_all = true;
        }
        if self.preblur_cache.drain_completed() {
            self.dirty_all = true;
        }
        let now = Instant::now();
        let dir = self.catalog.direction();
        let tokens = DesignTokens::resolve(
            &config.appearance,
            &to_ui_visual(&self.visual_prefs),
            &self.os_build,
            dir == LayoutDirection::Rtl,
        );
        self.anim.sync_workspace_with_prefs(
            doc.state(),
            placements,
            boxes_visible,
            motion,
            self.visual_prefs.reduce_animations,
            config.boxes.cursor_away_fade_enabled,
            config.appearance.title_font_size_dip,
            tokens.text_scale,
        );
        let step = self.anim.step(now, motion, &self.visual_prefs);
        for id in &step.dirty_boxes {
            self.dirty_boxes.insert(*id);
        }
        for dbox in &doc.state().boxes {
            if !self.last_px_rects.contains_key(&dbox.id) {
                self.dirty_boxes.insert(dbox.id);
            }
        }
        self.release_idle_glass_if_unused(renderer, doc, config, boxes_visible, &tokens);
        (now, step, dir, tokens)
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
            && doc.state().boxes.iter().any(|b| {
                self.anim
                    .snapshot(b.id)
                    .is_some_and(|s| s.backdrop_opacity < 0.99)
            });
        if !any_glass_box {
            self.preblur_cache.release_gpu_resources(renderer);
        }
    }
}

fn to_ui_visual(os: &OsVisualPreferences) -> OsVisualSnapshot {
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
