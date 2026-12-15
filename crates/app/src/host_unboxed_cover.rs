//! Opaque 1:1 wallpaper-backed handoff cover and icon-cache warmup for `UnboxedDesktopOverlay`.
#![cfg(windows)]

use std::time::{Duration, Instant};

use deskr_core::DesktopIconStyleConfig;
use deskr_features::icon_viewport::IconViewportCoordinator;
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_platform_windows::wallpaper_cover::capture_work_area_wallpaper_cover;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BitmapId, BitmapPixelFormat, BitmapUpload, Color, DesignTokens, LayoutDirection,
    RendererBackend, UnboxedOpaqueCover,
};

use super::HostUnboxedState;

const ICON_WARMUP_MAX_WAIT: Duration = Duration::from_millis(450);

/// Tracks temporary opaque wallpaper-cover GPU residency and pre-hide icon warmup state.
#[derive(Debug, Default)]
pub(super) struct OverlayCoverState {
    pub(super) active: bool,
    pub(super) bg_rgb: u32,
    pub(super) bitmap: Option<BitmapId>,
    pub(super) bitmap_epoch: u64,
    pub(super) warmup_started_at: Option<Instant>,
    pub(super) warmup_submitted: bool,
    pub(super) warmup_ready: bool,
}

impl OverlayCoverState {
    pub(super) fn begin_warmup(&mut self, has_entries: bool) {
        self.active = false;
        self.warmup_started_at = has_entries.then(Instant::now);
        self.warmup_submitted = false;
        self.warmup_ready = !has_entries;
    }

    pub(super) fn reset(&mut self) {
        self.active = false;
        self.warmup_started_at = None;
        self.warmup_submitted = false;
        self.warmup_ready = false;
    }

    pub(super) fn as_ui_cover(&self, current_epoch: u64) -> Option<UnboxedOpaqueCover> {
        if !self.active {
            return None;
        }
        let r = ((self.bg_rgb >> 16) & 0xFF) as u8;
        let g = ((self.bg_rgb >> 8) & 0xFF) as u8;
        let b = (self.bg_rgb & 0xFF) as u8;
        let wallpaper = self.bitmap.filter(|_| self.bitmap_epoch == current_epoch);
        Some(UnboxedOpaqueCover {
            bg_color: Color::rgb(r, g, b),
            wallpaper,
        })
    }
}

impl HostUnboxedState {
    /// Returns `true` when the opaque wallpaper handoff cover is currently painted.
    #[must_use]
    pub(crate) fn is_cover_active(&self) -> bool {
        self.cover.active
    }

    /// Returns `true` while initial desktop icons are warming up before hiding `SHELLDLL_DefView`.
    #[must_use]
    pub(crate) fn is_warming_up(&self) -> bool {
        self.active && !self.cover.warmup_ready && !self.entries.is_empty()
    }

    /// Destroys any temporary wallpaper cover GPU bitmap so idle GPU memory remains `0 B`.
    pub(crate) fn release_cover_bitmap(&mut self, renderer: &mut D2dRenderer) {
        if let Some(bmp) = self.cover.bitmap.take() {
            let _ = renderer.destroy_bitmap(bmp);
        }
        self.cover.bitmap_epoch = 0;
    }

    /// Clears active opaque-cover flag and frees any temporary cover GPU bitmap.
    pub(crate) fn clear_cover_state(&mut self, renderer: &mut D2dRenderer) {
        self.cover.active = false;
        self.release_cover_bitmap(renderer);
    }

    /// Advances pre-hide icon extraction/GPU upload while `UnboxedDesktopOverlay` remains hidden.
    pub(super) fn warmup_icons_step(
        &mut self,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
    ) {
        if !self.active || self.cover.warmup_ready {
            return;
        }
        if self.entries.is_empty() {
            self.cover.warmup_ready = true;
            return;
        }
        let started = *self
            .cover
            .warmup_started_at
            .get_or_insert_with(Instant::now);
        let icon_dip = self.overlay_metrics(renderer.bitmap_epoch()).icon_size_dip;
        let (bitmaps, _) = self.resolve_overlay_icons(icon_dip, renderer, icons);
        let all_loaded = bitmaps.iter().all(Option::is_some);
        let worker_idle =
            self.cover.warmup_submitted && icons.stats().2 == 0 && !icons.has_pending_gpu_uploads();
        let timed_out = started.elapsed() >= ICON_WARMUP_MAX_WAIT;
        self.cover.warmup_submitted = true;
        if all_loaded || worker_idle || timed_out {
            self.cover.warmup_ready = true;
            self.dirty = true;
        }
    }

    /// Paints an opaque 1:1 wallpaper-backed frame + all unboxed icons onto `UnboxedDesktopOverlay`
    /// and commits it to DirectComposition so `SHELLDLL_DefView` is completely occluded during
    /// `SW_HIDE` or `SW_SHOW`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin_handoff_cover(
        &mut self,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        icon_style: &DesktopIconStyleConfig,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
    ) -> bool {
        let Some(sid) = self.surface_id else {
            return false;
        };
        if !self.active {
            return false;
        }
        self.ensure_cover_bitmap(renderer);
        self.cover.active = true;
        let ok = self.draw_overlay_scene(sid, renderer, icons, icon_style, tokens, dir, locale);
        if ok && renderer.commit_batch().is_ok() {
            if let Some(ov) = manager.unboxed_overlay() {
                ov.set_visible(true);
            }
            self.last_render_ok = true;
            self.dirty = false;
            return true;
        }
        self.clear_cover_state(renderer);
        false
    }

    /// Drops the opaque wallpaper cover back to normal transparent overlay rendering and releases
    /// the temporary cover GPU bitmap immediately.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn end_handoff_cover(
        &mut self,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        icon_style: &DesktopIconStyleConfig,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
        stay_visible: bool,
    ) {
        self.cover.active = false;
        self.release_cover_bitmap(renderer);
        let has_content = !self.entries.is_empty()
            || self.external_drag.is_some()
            || self.marquee.as_ref().is_some_and(|m| m.active);
        if stay_visible
            && has_content
            && let Some(sid) = self.surface_id
        {
            let ok = self.draw_overlay_scene(sid, renderer, icons, icon_style, tokens, dir, locale);
            let committed = ok && renderer.commit_batch().is_ok();
            self.last_render_ok = committed;
            self.dirty = false;
            if let Some(ov) = manager.unboxed_overlay() {
                ov.set_visible(true);
            }
        } else {
            if let Some(ov) = manager.unboxed_overlay() {
                ov.set_visible(false);
            }
            self.dirty = true;
        }
    }

    fn ensure_cover_bitmap(&mut self, renderer: &mut D2dRenderer) {
        let epoch = renderer.bitmap_epoch();
        if self.cover.bitmap.is_some() && self.cover.bitmap_epoch == epoch {
            return;
        }
        self.release_cover_bitmap(renderer);
        let captured = capture_work_area_wallpaper_cover(self.work_area_px);
        self.cover.bg_rgb = captured.bg_rgb;
        if let Some(bmp) = captured.bitmap {
            let upload = BitmapUpload {
                width: bmp.width,
                height: bmp.height,
                stride: bmp.width.saturating_mul(4),
                format: BitmapPixelFormat::Bgra8Premul,
                dpi: self.dpi.max(96) as f32,
                pixels: &bmp.pixels,
            };
            if let Ok(id) = renderer.upload_bitmap(upload) {
                self.cover.bitmap = Some(id);
                self.cover.bitmap_epoch = renderer.bitmap_epoch();
            }
        }
    }
}
