//! Direct2D, DirectWrite, and DirectComposition renderer backend for `deskr`.
//!
//! Selected by Spike S2 (M0.3) and documented in `docs/adr/0002-s2-renderer-selection.md`.

#[cfg(windows)]
mod device;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod surface;
#[cfg(windows)]
mod text;

use std::collections::BTreeMap;

use deskr_core::ThemeTokens;
use deskr_platform::PlatformError;
use deskr_ui_kit::{
    FrameScene, FrameStats, NativeSurfaceHandle, RendererBackend, SceneNode, SurfaceConfig,
    TextMeasurer, TextMetrics, TextRequest, UiError,
};
use thiserror::Error;

#[cfg(windows)]
use device::D2dSharedDevice;
#[cfg(windows)]
use surface::{D2dCompSurface, SurfaceRenderErr};
#[cfg(windows)]
use text::{TextFormatCache, measure_text_layout};

/// Errors raised during renderer initialization or frame submission.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum RenderError {
    /// Scene validation failed before drawing.
    #[error("invalid scene node: {0}")]
    InvalidScene(#[from] UiError),
    /// Platform graphics surface is unavailable.
    #[error("platform surface error: {0}")]
    Platform(#[from] PlatformError),
}

/// Direct2D + DirectWrite + DirectComposition implementation of [`RendererBackend`].
#[derive(Default)]
pub struct D2dRenderer {
    #[cfg(windows)]
    device: Option<D2dSharedDevice>,
    #[cfg(windows)]
    surfaces: BTreeMap<u64, D2dCompSurface>,
    #[cfg(windows)]
    fmt_cache: TextFormatCache,
    #[cfg(windows)]
    next_id: u64,
    #[cfg(windows)]
    prefer_hardware: bool,
    #[cfg(windows)]
    recreate_count: u32,
    #[cfg(not(windows))]
    _surfaces: BTreeMap<u64, SurfaceConfig>,
}

/// Backward-compatible alias for [`D2dRenderer`].
pub type D2dRendererStub = D2dRenderer;

impl D2dRenderer {
    /// Creates and eagerly initializes a hardware-accelerated (with WARP fallback) renderer.
    pub fn new() -> Result<Self, UiError> {
        let mut renderer = Self::new_lazy(true);
        renderer.ensure_device()?;
        Ok(renderer)
    }

    /// Creates a lazy-initialized renderer (no D3D11/D2D allocations until first surface/measure).
    #[must_use]
    pub fn new_lazy(prefer_hardware: bool) -> Self {
        #[cfg(not(windows))]
        let _ = prefer_hardware;
        Self {
            #[cfg(windows)]
            device: None,
            #[cfg(windows)]
            surfaces: BTreeMap::new(),
            #[cfg(windows)]
            fmt_cache: TextFormatCache::default(),
            #[cfg(windows)]
            next_id: 0,
            #[cfg(windows)]
            prefer_hardware,
            #[cfg(windows)]
            recreate_count: 0,
            #[cfg(not(windows))]
            _surfaces: BTreeMap::new(),
        }
    }

    /// Creates an explicit WARP software-adapter D2D/DComp renderer for headless/CI verification.
    pub fn new_warp() -> Result<Self, UiError> {
        let mut renderer = Self::new_lazy(false);
        renderer.ensure_device()?;
        Ok(renderer)
    }

    /// Validates a legacy [`SceneNode`] frame against active theme tokens without allocating.
    pub fn validate_frame(
        &self,
        node: &SceneNode,
        _theme: &ThemeTokens,
    ) -> Result<(), RenderError> {
        node.validate()?;
        Ok(())
    }

    /// Returns `true` when the active D3D11 device uses WARP fallback.
    #[must_use]
    pub fn is_warp(&self) -> bool {
        #[cfg(windows)]
        {
            self.device.as_ref().is_some_and(|d| d.is_warp)
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Returns the number of device-lost recreations performed by this renderer.
    #[must_use]
    pub const fn device_recreation_count(&self) -> u32 {
        #[cfg(windows)]
        {
            self.recreate_count
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    #[cfg(windows)]
    fn ensure_device(&mut self) -> Result<&D2dSharedDevice, UiError> {
        if self.device.is_none() {
            self.device = Some(D2dSharedDevice::new(self.prefer_hardware)?);
        }
        self.device
            .as_ref()
            .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))
    }

    #[cfg(not(windows))]
    fn ensure_device(&mut self) -> Result<(), UiError> {
        Err(UiError::Backend(
            "Direct2D/DirectComposition requires Windows".into(),
        ))
    }

    #[cfg(windows)]
    fn rebuild_all_surfaces(&mut self) -> Result<(), UiError> {
        let specs: Vec<(u64, NativeSurfaceHandle, SurfaceConfig)> = self
            .surfaces
            .iter()
            .map(|(&id, s)| (id, s.handle, s.config))
            .collect();
        self.surfaces.clear();
        self.fmt_cache.clear();
        self.device = Some(D2dSharedDevice::new(self.prefer_hardware)?);
        self.recreate_count = self.recreate_count.saturating_add(1);
        let device = self
            .device
            .as_ref()
            .ok_or_else(|| UiError::Backend("device rebuild failed".into()))?;
        for (id, handle, cfg) in specs {
            let rebuilt = D2dCompSurface::create(device, handle, cfg)?;
            self.surfaces.insert(id, rebuilt);
        }
        Ok(())
    }
}

impl RendererBackend for D2dRenderer {
    fn backend_name(&self) -> &'static str {
        "direct2d-dcomp"
    }

    fn create_surface(
        &mut self,
        handle: NativeSurfaceHandle,
        config: SurfaceConfig,
    ) -> Result<u64, UiError> {
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let device = self
                .device
                .as_ref()
                .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
            let surf = D2dCompSurface::create(device, handle, config)?;
            self.next_id += 1;
            let id = self.next_id;
            self.surfaces.insert(id, surf);
            Ok(id)
        }
        #[cfg(not(windows))]
        {
            let _ = (handle, config);
            Err(UiError::Backend(
                "Direct2D/DirectComposition requires Windows".into(),
            ))
        }
    }

    fn resize_surface(
        &mut self,
        surface_id: u64,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<(), UiError> {
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let device = self
                .device
                .as_ref()
                .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
            let surf = self
                .surfaces
                .get_mut(&surface_id)
                .ok_or(UiError::SurfaceNotFound(surface_id))?;
            match surf.resize(device, width, height, dpi) {
                Ok(()) => Ok(()),
                Err(SurfaceRenderErr::DeviceLost(_)) => {
                    self.rebuild_all_surfaces()?;
                    let dev = self
                        .device
                        .as_ref()
                        .ok_or_else(|| UiError::Backend("device unavailable".into()))?;
                    let rebuilt = self
                        .surfaces
                        .get_mut(&surface_id)
                        .ok_or(UiError::SurfaceNotFound(surface_id))?;
                    rebuilt.resize(dev, width, height, dpi).map_err(unwrap_err)
                }
                Err(SurfaceRenderErr::Other(e)) => Err(e),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (surface_id, width, height, dpi);
            Err(UiError::Backend(
                "Direct2D/DirectComposition requires Windows".into(),
            ))
        }
    }

    fn render_frame(&mut self, surface_id: u64, scene: &FrameScene) -> Result<FrameStats, UiError> {
        scene.validate()?;
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let first = {
                let device = self
                    .device
                    .as_ref()
                    .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
                let surf = self
                    .surfaces
                    .get_mut(&surface_id)
                    .ok_or(UiError::SurfaceNotFound(surface_id))?;
                surf.render_frame(device, &mut self.fmt_cache, scene)
            };
            match first {
                Ok(stats) => Ok(stats),
                Err(SurfaceRenderErr::DeviceLost(_)) => {
                    self.rebuild_all_surfaces()?;
                    let device = self
                        .device
                        .as_ref()
                        .ok_or_else(|| UiError::Backend("device unavailable".into()))?;
                    let surf = self
                        .surfaces
                        .get_mut(&surface_id)
                        .ok_or(UiError::SurfaceNotFound(surface_id))?;
                    surf.render_frame(device, &mut self.fmt_cache, scene)
                        .map_err(unwrap_err)
                }
                Err(SurfaceRenderErr::Other(e)) => Err(e),
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (surface_id, scene);
            Err(UiError::Backend(
                "Direct2D/DirectComposition requires Windows".into(),
            ))
        }
    }

    fn destroy_surface(&mut self, surface_id: u64) -> Result<(), UiError> {
        #[cfg(windows)]
        {
            if self.surfaces.remove(&surface_id).is_none() {
                return Err(UiError::SurfaceNotFound(surface_id));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = surface_id;
            Err(UiError::Backend(
                "Direct2D/DirectComposition requires Windows".into(),
            ))
        }
    }
}

impl TextMeasurer for D2dRenderer {
    fn measure_text(&mut self, req: &TextRequest, _dpi: f32) -> Result<TextMetrics, UiError> {
        #[cfg(windows)]
        {
            let _ = self.ensure_device()?;
            let device = self
                .device
                .as_ref()
                .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
            measure_text_layout(&device.dwrite_factory, &mut self.fmt_cache, req)
        }
        #[cfg(not(windows))]
        {
            let _ = req;
            Err(UiError::Backend("DirectWrite requires Windows".into()))
        }
    }
}

#[cfg(windows)]
fn unwrap_err(err: SurfaceRenderErr) -> UiError {
    match err {
        SurfaceRenderErr::DeviceLost(msg) => UiError::Backend(format!("device lost: {msg}")),
        SurfaceRenderErr::Other(e) => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_ui_kit::{LayoutDirection, Rect, TextDirection, TextStyle};

    #[test]
    fn renderer_validates_scene_node() {
        let renderer = D2dRenderer::new_lazy(true);
        let node = SceneNode {
            width: 400.0,
            height: 300.0,
            direction: LayoutDirection::Ltr,
            motion: Default::default(),
        };
        assert!(
            renderer
                .validate_frame(&node, &ThemeTokens::default())
                .is_ok()
        );
    }

    #[cfg(windows)]
    #[test]
    fn d2d_warp_device_and_arabic_rtl_text_measure_succeed() {
        let mut renderer = match D2dRenderer::new_warp() {
            Ok(r) => r,
            Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
        };
        assert!(renderer.is_warp());
        let req = TextRequest {
            text: "مرحبا deskr 2026 - الصناديق الذكية ١٢:٣٠".to_owned(),
            bounds: Rect::new(16.0, 12.0, 360.0, 48.0),
            style: TextStyle {
                direction: TextDirection::Rtl,
                locale: "ar".to_owned(),
                ..TextStyle::default()
            },
            single_line: true,
        };
        let metrics = match renderer.measure_text(&req, 96.0) {
            Ok(m) => m,
            Err(err) => panic!("Arabic RTL measure_text failed: {err}"),
        };
        assert!(metrics.width > 20.0);
        assert!(metrics.height > 8.0);
        assert_eq!(metrics.line_count, 1);
    }
}
