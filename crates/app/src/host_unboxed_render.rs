//! Scene building and DirectComposition submission for `UnboxedDesktopOverlay`.
#![cfg(windows)]

use deskr_core::{DesktopIconStyleConfig, RectI32, px_to_dip};
use deskr_features::icon_viewport::{IconViewportCoordinator, UnboxedIconQuery};
use deskr_features::unboxed_grid::{DesktopGridSpec, stable_identity_key};
use deskr_platform_windows::desktop_manager::WindowsDesktopManager;
use deskr_render_d2d::D2dRenderer;
use deskr_ui_kit::{
    BitmapId, DesignTokens, FontWeight, LayoutDirection, Rect, RendererBackend,
    UnboxedOverlayMetrics, UnboxedTileView, build_unboxed_overlay_scene_with_metrics,
};

use super::HostUnboxedState;
use crate::host_unboxed_drag::{UnboxedMarqueeState, build_active_drag_ghost};

impl HostUnboxedState {
    /// Returns the active native-matched desktop grid spec (or computes one from fallback metrics).
    pub(crate) fn active_grid(&self, fallback_wa: RectI32, fallback_dpi: u32) -> DesktopGridSpec {
        if let Some(g) = self.grid {
            return g;
        }
        let wa = if self.work_area_px.width > 0 && self.work_area_px.height > 0 {
            self.work_area_px
        } else {
            fallback_wa
        };
        let dpi = if self.work_area_px.width > 0 {
            self.dpi
        } else {
            fallback_dpi
        }
        .max(96);
        let samples = self.native_position_samples();
        DesktopGridSpec::from_native_metrics(
            wa,
            dpi,
            self.native_metrics.icon_size_px,
            self.native_metrics.spacing_px,
            &samples,
        )
    }

    pub(super) fn native_position_samples(&self) -> Vec<(i32, i32)> {
        let mut samples: Vec<(i32, i32)> = self
            .cached_shell_items
            .iter()
            .filter_map(|s| s.original_pos_px)
            .collect();
        if samples.len() < 2 {
            samples.extend(self.saved_positions.values().copied());
        }
        samples
    }

    /// Renders the overlay frame if dirty, returning `(dcomp_drew, became_visible)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_if_dirty(
        &mut self,
        enabled: bool,
        boxes_visible: bool,
        native_icons_hidden: bool,
        manager: &WindowsDesktopManager,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        icon_style: &DesktopIconStyleConfig,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
    ) -> (bool, bool) {
        if !enabled {
            self.last_render_ok = true;
            return (false, false);
        }
        if !native_icons_hidden && !self.cover.active {
            if let Some(ov) = manager.unboxed_overlay() {
                ov.set_visible(false);
            }
            self.warmup_icons_step(renderer, icons);
            self.last_render_ok = self.surface_id.is_some();
            return (false, false);
        }
        let has_content = !self.entries.is_empty()
            || self.cover.active
            || self.external_drag.is_some()
            || self.marquee.as_ref().is_some_and(|m| m.active);
        let want_vis = (boxes_visible || self.cover.active) && has_content;
        let became_visible = manager
            .unboxed_overlay()
            .is_some_and(|w| w.set_visible(want_vis) && want_vis);
        if !has_content || !self.dirty {
            self.last_render_ok = true;
            self.dirty = false;
            return (false, became_visible);
        }
        let Some(sid) = self.surface_id else {
            self.last_render_ok = false;
            return (false, became_visible);
        };
        let ok = self.draw_overlay_scene(sid, renderer, icons, icon_style, tokens, dir, locale);
        self.last_render_ok = ok;
        self.dirty = false;
        (ok, became_visible)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_overlay_scene(
        &mut self,
        sid: u64,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
        icon_style: &DesktopIconStyleConfig,
        tokens: &DesignTokens,
        dir: LayoutDirection,
        locale: &str,
    ) -> bool {
        let overlay_metrics = self.overlay_metrics(renderer.bitmap_epoch());
        let (bitmaps, ext_icon) =
            self.resolve_overlay_icons(overlay_metrics.icon_size_dip, renderer, icons);
        let drag_active = self.drag.as_ref().is_some_and(|d| d.active);
        let marquee_rect = self
            .marquee
            .as_ref()
            .filter(|m| m.active)
            .map(UnboxedMarqueeState::rect_dip);
        let mut scene = std::mem::take(&mut self.scene);
        let ok = {
            let tiles = self.build_overlay_tiles(&bitmaps, drag_active, marquee_rect);
            let ghost = build_active_drag_ghost(
                self.drag.as_ref(),
                self.external_drag.as_ref(),
                &self.entries,
                &self.tile_rects_dip,
                &bitmaps,
                ext_icon,
            );
            let w_dip = px_to_dip(self.work_area_px.width.max(1), self.dpi.max(96));
            let h_dip = px_to_dip(self.work_area_px.height.max(1), self.dpi.max(96));
            build_unboxed_overlay_scene_with_metrics(
                w_dip,
                h_dip,
                &tiles,
                ghost.as_ref(),
                marquee_rect,
                icon_style,
                &overlay_metrics,
                tokens,
                dir,
                locale,
                &mut scene,
            );
            renderer.render_frame_deferred(sid, &scene).is_ok()
        };
        self.scene = scene;
        ok
    }

    pub(crate) fn overlay_metrics(&self, current_epoch: u64) -> UnboxedOverlayMetrics {
        let dpi = self.dpi.max(96);
        let icon_size_dip = px_to_dip(self.native_metrics.icon_size_px.clamp(16, 256), dpi);
        let icon_top_pad_dip = self
            .grid
            .map_or(6.0, |g| px_to_dip(g.icon_top_pad_px.max(0), dpi));
        let label_font_size_dip =
            (self.native_metrics.label_font_size_px * 96.0 / dpi as f32).clamp(8.0, 48.0);
        let label_font_weight = match self.native_metrics.label_font_weight {
            w if w >= 650 => FontWeight::Bold,
            w if w >= 550 => FontWeight::SemiBold,
            w if w >= 450 => FontWeight::Medium,
            _ => FontWeight::Regular,
        };
        UnboxedOverlayMetrics {
            icon_size_dip,
            icon_top_pad_dip,
            label_gap_dip: 4.0,
            label_font_family: self.native_metrics.label_font_family.clone(),
            label_font_size_dip,
            label_font_weight,
            opaque_cover: self.cover.as_ui_cover(current_epoch),
        }
    }

    pub(super) fn resolve_overlay_icons(
        &self,
        icon_dip: f32,
        renderer: &mut D2dRenderer,
        icons: &mut IconViewportCoordinator,
    ) -> (Vec<Option<BitmapId>>, Option<BitmapId>) {
        let dpi_f = self.dpi.max(96) as f32;
        let icon_reqs: Vec<UnboxedIconQuery> = self
            .entries
            .iter()
            .map(|e| (e.source.clone(), e.path.clone(), e.content_stamp))
            .collect();
        let bitmaps = icons.resolve_unboxed_icons(&icon_reqs, icon_dip, dpi_f, renderer);
        let ext_icon = self.external_drag.as_ref().and_then(|ext| {
            let q = [(ext.source.clone(), ext.path.clone(), ext.content_stamp)];
            icons
                .resolve_unboxed_icons(&q, icon_dip, dpi_f, renderer)
                .into_iter()
                .next()
                .flatten()
        });
        (bitmaps, ext_icon)
    }

    fn build_overlay_tiles<'a>(
        &'a self,
        bitmaps: &[Option<BitmapId>],
        drag_active: bool,
        marquee_rect: Option<Rect>,
    ) -> Vec<UnboxedTileView<'a>> {
        self.entries
            .iter()
            .zip(self.tile_rects_dip.iter())
            .zip(bitmaps.iter())
            .enumerate()
            .map(|(idx, ((entry, &rect_dip), &icon))| UnboxedTileView {
                rect_dip,
                label: &entry.display_name,
                icon,
                is_hovered: self.hovered_idx == Some(idx) && !drag_active && marquee_rect.is_none(),
                is_selected: self
                    .selected_keys
                    .contains(&stable_identity_key(&entry.identity)),
                is_drag_source: drag_active
                    && self.drag.as_ref().is_some_and(|d| d.contains_idx(idx)),
            })
            .collect()
    }
}
