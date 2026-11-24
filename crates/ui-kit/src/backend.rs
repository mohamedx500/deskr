//! Renderer backend trait and headless no-op implementation.

use std::collections::BTreeMap;

use crate::UiError;
use crate::scene::FrameScene;
use crate::text::{TextMeasurer, TextMetrics, TextRequest};

/// Opaque native window/surface handle (`HWND` on Windows as `isize`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NativeSurfaceHandle(pub isize);

/// Initial surface configuration passed to [`RendererBackend::create_surface`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceConfig {
    /// Physical surface width in pixels.
    pub width: u32,
    /// Physical surface height in pixels.
    pub height: u32,
    /// Active surface DPI (`96.0` = 100%).
    pub dpi: f32,
    /// Requests premultiplied alpha composition against desktop background.
    pub premultiplied_alpha: bool,
}

impl Default for SurfaceConfig {
    fn default() -> Self {
        Self {
            width: 420,
            height: 320,
            dpi: 96.0,
            premultiplied_alpha: true,
        }
    }
}

/// Per-frame timing and work counters returned by [`RendererBackend::render_frame`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FrameStats {
    /// Draw-op recording/encoding duration in microseconds.
    pub encode_us: u64,
    /// Present/commit duration in microseconds.
    pub commit_us: u64,
    /// Number of [`crate::scene::DrawOp`] entries processed.
    pub ops_rendered: usize,
    /// Approximate dirty area updated in physical pixels.
    pub dirty_area_px: u64,
}

/// Platform-agnostic GPU or software surface renderer contract.
pub trait RendererBackend {
    /// Returns a human-readable backend identifier.
    fn backend_name(&self) -> &'static str;

    /// Binds and allocates a render target surface for `handle`, returning a surface ID.
    fn create_surface(
        &mut self,
        handle: NativeSurfaceHandle,
        config: SurfaceConfig,
    ) -> Result<u64, UiError>;

    /// Resizes an existing surface and updates its DPI scale.
    fn resize_surface(
        &mut self,
        surface_id: u64,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<(), UiError>;

    /// Renders `scene` into `surface_id` and commits any updated dirty region.
    fn render_frame(&mut self, surface_id: u64, scene: &FrameScene) -> Result<FrameStats, UiError>;

    /// Releases resources associated with `surface_id`.
    fn destroy_surface(&mut self, surface_id: u64) -> Result<(), UiError>;
}

/// Convenience subtrait for desktop box surface renderers implementing [`RendererBackend`].
pub trait BoxSurfaceRenderer: RendererBackend {}

impl<T: RendererBackend + ?Sized> BoxSurfaceRenderer for T {}

/// Headless no-op backend for Linux and unit tests.
#[derive(Debug, Default)]
pub struct NoopRenderer {
    next_id: u64,
    surfaces: BTreeMap<u64, SurfaceConfig>,
}

impl RendererBackend for NoopRenderer {
    fn backend_name(&self) -> &'static str {
        "noop"
    }

    fn create_surface(
        &mut self,
        _handle: NativeSurfaceHandle,
        config: SurfaceConfig,
    ) -> Result<u64, UiError> {
        if config.width == 0 || config.height == 0 || !config.dpi.is_finite() || config.dpi <= 0.0 {
            return Err(UiError::InvalidMetric(
                "surface dimensions and dpi must be finite and positive",
            ));
        }
        self.next_id += 1;
        let id = self.next_id;
        self.surfaces.insert(id, config);
        Ok(id)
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
        let Some(cfg) = self.surfaces.get_mut(&surface_id) else {
            return Err(UiError::SurfaceNotFound(surface_id));
        };
        cfg.width = width;
        cfg.height = height;
        cfg.dpi = dpi;
        Ok(())
    }

    fn render_frame(&mut self, surface_id: u64, scene: &FrameScene) -> Result<FrameStats, UiError> {
        scene.validate()?;
        let Some(cfg) = self.surfaces.get(&surface_id) else {
            return Err(UiError::SurfaceNotFound(surface_id));
        };
        let scale = f64::from(cfg.dpi) / 96.0;
        let dirty_area_px = match scene.dirty_rect {
            Some(r) => ((f64::from(r.width) * scale) * (f64::from(r.height) * scale)) as u64,
            None => u64::from(cfg.width) * u64::from(cfg.height),
        };
        Ok(FrameStats {
            encode_us: 0,
            commit_us: 0,
            ops_rendered: scene.ops.len(),
            dirty_area_px,
        })
    }

    fn destroy_surface(&mut self, surface_id: u64) -> Result<(), UiError> {
        if self.surfaces.remove(&surface_id).is_none() {
            return Err(UiError::SurfaceNotFound(surface_id));
        }
        Ok(())
    }
}

impl TextMeasurer for NoopRenderer {
    fn measure_text(&mut self, req: &TextRequest, dpi: f32) -> Result<TextMetrics, UiError> {
        if !dpi.is_finite() || dpi <= 0.0 {
            return Err(UiError::InvalidMetric("dpi must be finite and positive"));
        }
        if !req.style.font_size.is_finite() || req.style.font_size <= 0.0 {
            return Err(UiError::InvalidMetric(
                "font_size must be finite and positive",
            ));
        }
        let chars = req.text.chars().count() as f32;
        let est_w = (chars * req.style.font_size * 0.55).min(req.bounds.width.max(1.0));
        let est_h = (req.style.font_size * 1.35).min(req.bounds.height.max(req.style.font_size));
        Ok(TextMetrics {
            width: est_w,
            height: est_h,
            line_count: 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LayoutDirection;
    use crate::geometry::Rect;
    use crate::text::TextStyle;

    #[test]
    fn noop_renderer_tracks_surface_lifecycle() {
        let mut renderer = NoopRenderer::default();
        let id = match renderer.create_surface(NativeSurfaceHandle(1), SurfaceConfig::default()) {
            Ok(id) => id,
            Err(err) => panic!("create_surface failed: {err}"),
        };
        assert!(renderer.resize_surface(id, 840, 640, 192.0).is_ok());

        let mut scene = FrameScene::with_capacity(420.0, 320.0, LayoutDirection::Ltr, 4);
        scene.dirty_rect = Some(Rect::new(0.0, 0.0, 100.0, 50.0));
        let stats = match renderer.render_frame(id, &scene) {
            Ok(s) => s,
            Err(err) => panic!("render_frame failed: {err}"),
        };
        assert_eq!(stats.dirty_area_px, 20_000);
        assert!(renderer.destroy_surface(id).is_ok());
        assert!(matches!(
            renderer.destroy_surface(id),
            Err(UiError::SurfaceNotFound(_))
        ));
    }

    #[test]
    fn noop_renderer_rejects_non_finite_or_non_positive_dpi_and_font_size() {
        let mut renderer = NoopRenderer::default();
        let valid_id =
            match renderer.create_surface(NativeSurfaceHandle(1), SurfaceConfig::default()) {
                Ok(id) => id,
                Err(err) => panic!("create_surface failed: {err}"),
            };

        for bad in [0.0, -96.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let cfg = SurfaceConfig {
                dpi: bad,
                ..SurfaceConfig::default()
            };
            assert!(matches!(
                renderer.create_surface(NativeSurfaceHandle(2), cfg),
                Err(UiError::InvalidMetric(_))
            ));
            assert!(matches!(
                renderer.resize_surface(valid_id, 420, 320, bad),
                Err(UiError::InvalidMetric(_))
            ));
            let ok_req = TextRequest {
                text: "test".to_owned(),
                bounds: Rect::new(0.0, 0.0, 100.0, 20.0),
                style: TextStyle::default(),
                single_line: true,
            };
            assert!(matches!(
                renderer.measure_text(&ok_req, bad),
                Err(UiError::InvalidMetric(_))
            ));
            let bad_font_req = TextRequest {
                style: TextStyle {
                    font_size: bad,
                    ..TextStyle::default()
                },
                ..ok_req
            };
            assert!(matches!(
                renderer.measure_text(&bad_font_req, 96.0),
                Err(UiError::InvalidMetric(_))
            ));
        }
    }
}
