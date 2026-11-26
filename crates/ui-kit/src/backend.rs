//! Renderer backend trait and headless no-op implementation.

use std::collections::BTreeMap;

use crate::UiError;
use crate::scene::{BitmapId, FrameScene};
use crate::text::{TextMeasurer, TextMetrics, TextRequest};

/// Supported premultiplied 32-bit pixel layouts for [`BitmapUpload`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BitmapPixelFormat {
    /// Premultiplied `[B, G, R, A]` matching Direct2D / DXGI `DXGI_FORMAT_B8G8R8A8_UNORM`.
    #[default]
    Bgra8Premul,
    /// Premultiplied `[R, G, B, A]` converted to BGRA8 on Windows upload if needed.
    Rgba8Premul,
}

/// CPU pixel payload uploaded to GPU/retained renderer storage via [`RendererBackend::upload_bitmap`].
#[derive(Debug, Clone, Copy)]
pub struct BitmapUpload<'a> {
    /// Physical bitmap width in pixels (`> 0`).
    pub width: u32,
    /// Physical bitmap height in pixels (`> 0`).
    pub height: u32,
    /// Byte stride between consecutive rows (`>= width * 4`).
    pub stride: u32,
    /// Premultiplied pixel byte layout.
    pub format: BitmapPixelFormat,
    /// Source bitmap DPI (`96.0` = 100%).
    pub dpi: f32,
    /// Borrowed pixel buffer (`len >= stride * height`).
    pub pixels: &'a [u8],
}

impl BitmapUpload<'_> {
    /// Validates positive dimensions, finite positive DPI, stride alignment, and buffer length.
    pub fn validate(&self) -> Result<(), UiError> {
        if self.width == 0 || self.height == 0 {
            return Err(UiError::InvalidMetric(
                "bitmap width and height must be positive",
            ));
        }
        if !self.dpi.is_finite() || self.dpi <= 0.0 {
            return Err(UiError::InvalidMetric(
                "bitmap dpi must be finite and positive",
            ));
        }
        let min_stride = self
            .width
            .checked_mul(4)
            .ok_or(UiError::InvalidMetric("bitmap width stride overflow"))?;
        if self.stride < min_stride {
            return Err(UiError::InvalidMetric(
                "bitmap stride must be at least width * 4",
            ));
        }
        let required = (self.stride as usize)
            .checked_mul(self.height as usize)
            .ok_or(UiError::InvalidMetric("bitmap byte size overflow"))?;
        if self.pixels.len() < required {
            return Err(UiError::InvalidMetric(
                "bitmap pixel buffer shorter than stride * height",
            ));
        }
        Ok(())
    }
}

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

    /// Renders `scene` into `surface_id` without immediately committing the composition batch.
    ///
    /// Callers updating multiple surfaces in one frame should invoke this for each surface and
    /// then call [`RendererBackend::commit_batch`] once to commit all updates atomically.
    fn render_frame_deferred(
        &mut self,
        surface_id: u64,
        scene: &FrameScene,
    ) -> Result<FrameStats, UiError> {
        self.render_frame(surface_id, scene)
    }

    /// Commits any pending updates recorded via [`RendererBackend::render_frame_deferred`].
    fn commit_batch(&mut self) -> Result<(), UiError> {
        Ok(())
    }

    /// Updates whole-surface composition opacity (`0.0..=1.0`) when supported by the backend.
    fn set_surface_opacity(&mut self, _surface_id: u64, _opacity: f32) -> Result<(), UiError> {
        Ok(())
    }

    /// Releases resources associated with `surface_id`.
    fn destroy_surface(&mut self, surface_id: u64) -> Result<(), UiError>;

    /// Uploads a validated CPU bitmap into renderer-owned storage and returns its [`BitmapId`].
    fn upload_bitmap(&mut self, upload: BitmapUpload<'_>) -> Result<BitmapId, UiError>;

    /// Destroys a previously uploaded bitmap handle.
    fn destroy_bitmap(&mut self, bitmap: BitmapId) -> Result<(), UiError>;

    /// Returns a monotonic epoch bumped whenever device loss invalidates GPU bitmaps.
    fn bitmap_epoch(&self) -> u64;
}

/// Convenience subtrait for desktop box surface renderers implementing [`RendererBackend`].
pub trait BoxSurfaceRenderer: RendererBackend {}

impl<T: RendererBackend + ?Sized> BoxSurfaceRenderer for T {}

/// Headless no-op backend for Linux and unit tests.
#[derive(Debug, Default)]
pub struct NoopRenderer {
    next_id: u64,
    next_bitmap_id: u64,
    bitmap_epoch: u64,
    surfaces: BTreeMap<u64, SurfaceConfig>,
    bitmaps: BTreeMap<u64, (u32, u32)>,
}

impl NoopRenderer {
    /// Simulates GPU device loss in tests by clearing resident bitmaps and bumping `bitmap_epoch`.
    pub fn simulate_device_loss(&mut self) {
        self.bitmaps.clear();
        self.bitmap_epoch = self.bitmap_epoch.saturating_add(1);
    }

    /// Returns the number of currently live bitmaps registered on this renderer.
    #[must_use]
    pub fn bitmap_count(&self) -> usize {
        self.bitmaps.len()
    }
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

    fn upload_bitmap(&mut self, upload: BitmapUpload<'_>) -> Result<BitmapId, UiError> {
        upload.validate()?;
        self.next_bitmap_id += 1;
        let id = self.next_bitmap_id;
        self.bitmaps.insert(id, (upload.width, upload.height));
        Ok(BitmapId(id))
    }

    fn destroy_bitmap(&mut self, bitmap: BitmapId) -> Result<(), UiError> {
        if self.bitmaps.remove(&bitmap.0).is_none() {
            return Err(UiError::BitmapNotFound(bitmap.0));
        }
        Ok(())
    }

    fn bitmap_epoch(&self) -> u64 {
        self.bitmap_epoch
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
#[path = "backend_tests.rs"]
mod tests;
