//! [`RendererBackend`] and [`TextMeasurer`] trait implementations for [`D2dRenderer`].

use deskr_ui_kit::{
    BitmapId, BitmapUpload, FrameScene, FrameStats, NativeSurfaceHandle, RendererBackend,
    SurfaceConfig, TextMeasurer, TextMetrics, TextRequest, UiError,
};

use crate::D2dRenderer;
#[cfg(windows)]
use crate::surface::D2dCompSurface;
#[cfg(windows)]
use crate::surface_retry::{
    commit_batch_with_retry, render_frame_with_retry, resize_surface_with_retry,
    set_surface_opacity_with_retry,
};
#[cfg(windows)]
use crate::text::measure_text_layout;

impl RendererBackend for D2dRenderer {
    fn backend_name(&self) -> &'static str {
        "direct2d-dcomp"
    }

    fn create_surface(
        &mut self,
        handle: NativeSurfaceHandle,
        config: SurfaceConfig,
    ) -> Result<u64, UiError> {
        if handle.0 == 0
            || config.width == 0
            || config.height == 0
            || !config.dpi.is_finite()
            || config.dpi <= 0.0
        {
            return Err(UiError::InvalidMetric(
                "HWND, dimensions, and dpi must be valid, finite, and positive",
            ));
        }
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let dev = self
                .device
                .as_ref()
                .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
            let surf = D2dCompSurface::create(dev, handle, config)?;
            self.next_id += 1;
            let id = self.next_id;
            self.surfaces.insert(id, surf);
            Ok(id)
        }
        #[cfg(not(windows))]
        {
            let _ = (handle, config);
            win_only_err()
        }
    }

    fn resize_surface(
        &mut self,
        surface_id: u64,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<(), UiError> {
        if width == 0 || height == 0 || !dpi.is_finite() || dpi <= 0.0 {
            return Err(UiError::InvalidMetric(
                "surface dimensions and dpi must be finite and positive",
            ));
        }
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            if resize_surface_with_retry(
                &mut self.device,
                &mut self.surfaces,
                &mut self.fmt_cache,
                &mut self.bitmaps,
                self.prefer_hardware,
                &mut self.recreate_count,
                surface_id,
                width,
                height,
                dpi,
            )? {
                self.pending_commit = true;
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (surface_id, width, height, dpi);
            win_only_err()
        }
    }

    fn render_frame(&mut self, surface_id: u64, scene: &FrameScene) -> Result<FrameStats, UiError> {
        self.submit_frame(surface_id, scene, true)
    }

    fn render_frame_deferred(
        &mut self,
        surface_id: u64,
        scene: &FrameScene,
    ) -> Result<FrameStats, UiError> {
        self.submit_frame(surface_id, scene, false)
    }

    fn commit_batch(&mut self) -> Result<(), UiError> {
        #[cfg(windows)]
        {
            if !self.pending_commit {
                return Ok(());
            }
            self.pending_commit = false;
            commit_batch_with_retry(
                &mut self.device,
                &mut self.surfaces,
                &mut self.fmt_cache,
                &mut self.bitmaps,
                self.prefer_hardware,
                &mut self.recreate_count,
            )
        }
        #[cfg(not(windows))]
        {
            Ok(())
        }
    }

    fn set_surface_opacity(&mut self, surface_id: u64, opacity: f32) -> Result<(), UiError> {
        if !opacity.is_finite() {
            return Err(UiError::InvalidMetric("surface opacity must be finite"));
        }
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            if set_surface_opacity_with_retry(
                &mut self.device,
                &mut self.surfaces,
                &mut self.fmt_cache,
                &mut self.bitmaps,
                self.prefer_hardware,
                &mut self.recreate_count,
                surface_id,
                opacity,
            )? {
                self.pending_commit = true;
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = (surface_id, opacity);
            win_only_err()
        }
    }

    fn destroy_surface(&mut self, surface_id: u64) -> Result<(), UiError> {
        #[cfg(windows)]
        {
            self.surfaces
                .remove(&surface_id)
                .map(|_| ())
                .ok_or(UiError::SurfaceNotFound(surface_id))
        }
        #[cfg(not(windows))]
        {
            let _ = surface_id;
            win_only_err()
        }
    }

    fn upload_bitmap(&mut self, upload: BitmapUpload<'_>) -> Result<BitmapId, UiError> {
        upload.validate()?;
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let dev = self
                .device
                .as_ref()
                .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
            self.bitmaps.upload(&dev.upload_dc, upload)
        }
        #[cfg(not(windows))]
        {
            win_only_err()
        }
    }

    fn destroy_bitmap(&mut self, bitmap: BitmapId) -> Result<(), UiError> {
        #[cfg(windows)]
        {
            self.bitmaps.destroy(bitmap)
        }
        #[cfg(not(windows))]
        {
            let _ = bitmap;
            win_only_err()
        }
    }

    fn bitmap_epoch(&self) -> u64 {
        #[cfg(windows)]
        {
            self.bitmaps.epoch()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }
}

impl D2dRenderer {
    fn submit_frame(
        &mut self,
        surface_id: u64,
        scene: &FrameScene,
        commit: bool,
    ) -> Result<FrameStats, UiError> {
        scene.validate()?;
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let stats = render_frame_with_retry(
                &mut self.device,
                &mut self.surfaces,
                &mut self.fmt_cache,
                &mut self.bitmaps,
                self.prefer_hardware,
                &mut self.recreate_count,
                surface_id,
                scene,
                commit,
            )?;
            if commit {
                if stats.dirty_area_px > 0 {
                    self.pending_commit = false;
                }
            } else if stats.dirty_area_px > 0 {
                self.pending_commit = true;
            }
            Ok(stats)
        }
        #[cfg(not(windows))]
        {
            let _ = (surface_id, scene, commit);
            win_only_err()
        }
    }
}

impl TextMeasurer for D2dRenderer {
    fn measure_text(&mut self, req: &TextRequest, dpi: f32) -> Result<TextMetrics, UiError> {
        if !dpi.is_finite() || dpi <= 0.0 {
            return Err(UiError::InvalidMetric("dpi must be finite and positive"));
        }
        if !req.style.font_size.is_finite() || req.style.font_size <= 0.0 {
            return Err(UiError::InvalidMetric(
                "font_size must be finite and positive",
            ));
        }
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let dev = self
                .device
                .as_ref()
                .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
            measure_text_layout(&dev.dwrite_factory, &mut self.fmt_cache, req)
        }
        #[cfg(not(windows))]
        {
            let _ = req;
            win_only_err()
        }
    }
}

#[cfg(not(windows))]
fn win_only_err<T>() -> Result<T, UiError> {
    Err(UiError::Backend(
        "Direct2D/DirectComposition requires Windows".into(),
    ))
}
