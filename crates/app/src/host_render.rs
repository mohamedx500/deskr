//! Live animation, lazy icon viewport, RTL scene builder, and DComp batch submission for `--host`.
#![cfg(windows)]

#[path = "host_render_step.rs"]
mod step;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use deskr_core::{BoxId, Config, ItemId};
use deskr_features::box_anim::BoxAnimRegistry;
use deskr_features::box_interaction::BoxInteractionMap;
use deskr_features::i18n::LocaleCatalog;
use deskr_features::icon_cache::IconCacheConfig;
use deskr_features::icon_viewport::IconViewportCoordinator;
use deskr_features::store::RedbStore;
use deskr_features::wallpaper_blur::{PreblurJobLauncher, WallpaperBackdropCache};
use deskr_platform::{OsVisualPreferences, PlatformError, VisualPreferencesProvider};
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use deskr_platform_windows::icon_extract::WindowsIconProvider;
use deskr_platform_windows::visual_prefs::WindowsVisualPreferencesProvider;
use deskr_platform_windows::wallpaper_query::WindowsWallpaperQuery;
use deskr_platform_windows::wic_preblur::WindowsPreblurCodec;
use deskr_ui_kit::{BoxHitMap, DesignTokens, FrameScene, LayoutDirection, OsVisualSnapshot};

use crate::host_item_drag::ActiveBoxItemDrag;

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
    pub(crate) last_tokens: DesignTokens,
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
    pub(crate) aux_restack_needed: bool,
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
        let catalog = LocaleCatalog::for_locale(&config.general.locale);
        let last_tokens = DesignTokens::resolve(
            &config.appearance,
            &to_ui_visual(&visual_prefs),
            &os_build,
            catalog.direction() == LayoutDirection::Rtl,
        );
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
            last_tokens,
            os_build,
            catalog,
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
            aux_restack_needed: false,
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
