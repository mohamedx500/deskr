//! Opaque wallpaper-backed `SHELLDLL_DefView` hide/restore handoff helpers for `WindowsSurfaceAdapter`.
#![cfg(windows)]

use deskr_ui_kit::RendererBackend;

use super::WindowsSurfaceAdapter;

impl WindowsSurfaceAdapter {
    pub(super) fn prepare_native_desktop_hide_op(&mut self) {
        if crate::host_adapter::is_headless_test_desktop() || !self.unboxed.is_active() {
            return;
        }
        let dir = self.render.catalog.direction();
        let locale = self.render.catalog.locale.clone();
        let tokens = self.render.last_tokens.clone();
        let style = self.last_icon_style.clone();
        let covered = self.unboxed.begin_handoff_cover(
            &self.manager,
            &mut self.renderer,
            &mut self.render.icons,
            &style,
            &tokens,
            dir,
            &locale,
        );
        if covered {
            self.pin_auxiliary_surfaces_bottom();
            deskr_platform_windows::icon_visibility::flush_dwm_frame();
        }
    }

    pub(super) fn on_native_desktop_hidden_op(&mut self) {
        if crate::host_adapter::is_headless_test_desktop() || !self.unboxed.is_cover_active() {
            return;
        }
        deskr_platform_windows::icon_visibility::flush_dwm_frame();
        let dir = self.render.catalog.direction();
        let locale = self.render.catalog.locale.clone();
        let tokens = self.render.last_tokens.clone();
        let style = self.last_icon_style.clone();
        self.unboxed.end_handoff_cover(
            &self.manager,
            &mut self.renderer,
            &mut self.render.icons,
            &style,
            &tokens,
            dir,
            &locale,
            self.last_boxes_visible && self.native_icons_hidden_by_deskr,
        );
    }

    pub(super) fn prepare_native_desktop_restore_op(&mut self) {
        if crate::host_adapter::is_headless_test_desktop() || !self.unboxed.is_active() {
            return;
        }
        let dir = self.render.catalog.direction();
        let locale = self.render.catalog.locale.clone();
        let tokens = self.render.last_tokens.clone();
        let style = self.last_icon_style.clone();
        let covered = self.unboxed.begin_handoff_cover(
            &self.manager,
            &mut self.renderer,
            &mut self.render.icons,
            &style,
            &tokens,
            dir,
            &locale,
        );
        if covered {
            self.pin_auxiliary_surfaces_bottom();
            deskr_platform_windows::icon_visibility::flush_dwm_frame();
        }
    }

    pub(super) fn commit_native_desktop_positions_visible_op(&mut self) {
        let targets = self.unboxed.take_pending_native_positions();
        if crate::host_adapter::is_headless_test_desktop() {
            return;
        }
        if !targets.is_empty() {
            let res = deskr_platform_windows::shell_desktop_view::position_native_desktop_items(
                &targets,
                &self.cached_monitors,
            );
            tracing::debug!(
                targets = targets.len(),
                ?res,
                "commit_native_desktop_positions_visible"
            );
        } else {
            deskr_platform_windows::icon_visibility::force_repaint_native_desktop();
        }
        // Flush two DWM composition frames while our opaque cover still occludes SHELLDLL_DefView
        // so Explorer's live visible redirection surface latches the fresh icon positions first.
        deskr_platform_windows::icon_visibility::flush_dwm_frame();
        deskr_platform_windows::icon_visibility::flush_dwm_frame();
    }

    pub(super) fn on_native_desktop_restored_op(&mut self) {
        let had_overlay = self.unboxed.is_active();
        self.unboxed.clear_cover_state(&mut self.renderer);
        self.native_icons_hidden_by_deskr = false;
        self.unboxed_enabled = false;
        self.backdrop_enabled = false;
        if self.unboxed.is_active() {
            self.dnd.sync_desktop_targets(&[]);
            self.unboxed.teardown_now(
                &mut self.manager,
                &mut self.renderer,
                self.last_desktop_root,
            );
        }
        if self.backdrop.is_some() {
            self.dnd.sync_desktop_targets(&[]);
            self.backdrop = None;
            self.last_backdrop_state = None;
        }
        let _ = self.renderer.commit_batch();
        self.sync_desktop_drop_targets();
        tracing::debug!(had_overlay, "on_native_desktop_restored dismissed overlay");
    }
}
