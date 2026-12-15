//! Direct2D, DirectWrite, and DirectComposition renderer backend for `deskr`.
//!
//! Selected by Spike S2 (M0.3) and documented in `docs/adr/0002-s2-renderer-selection.md`.

mod backend_impl;
#[cfg(windows)]
mod bitmap;
#[cfg(windows)]
mod device;
#[cfg(windows)]
mod draw;
#[cfg(windows)]
mod draw_bitmap;
#[cfg(windows)]
mod draw_superellipse;
#[cfg(windows)]
mod offscreen;
#[cfg(windows)]
mod surface;
#[cfg(windows)]
mod surface_retry;
#[cfg(windows)]
mod text;

use std::collections::BTreeMap;

use deskr_core::ThemeTokens;
use deskr_platform::PlatformError;
#[cfg(not(windows))]
use deskr_ui_kit::SurfaceConfig;
use deskr_ui_kit::{SceneNode, UiError};
use thiserror::Error;

#[cfg(windows)]
use bitmap::BitmapStore;
#[cfg(windows)]
use device::D2dSharedDevice;
#[cfg(windows)]
use surface::D2dCompSurface;
#[cfg(all(windows, test))]
use surface_retry::rebuild_surfaces;
#[cfg(windows)]
use text::TextFormatCache;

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

/// Direct2D + DirectWrite + DirectComposition implementation of [`deskr_ui_kit::RendererBackend`].
pub struct D2dRenderer {
    #[cfg(windows)]
    pub(crate) device: Option<D2dSharedDevice>,
    #[cfg(windows)]
    pub(crate) surfaces: BTreeMap<u64, D2dCompSurface>,
    #[cfg(windows)]
    pub(crate) fmt_cache: TextFormatCache,
    #[cfg(windows)]
    pub(crate) bitmaps: BitmapStore,
    #[cfg(windows)]
    pub(crate) next_id: u64,
    #[cfg(windows)]
    pub(crate) prefer_hardware: bool,
    #[cfg(windows)]
    pub(crate) recreate_count: u32,
    #[cfg(windows)]
    pub(crate) pending_commit: bool,
    #[cfg(not(windows))]
    pub(crate) _surfaces: BTreeMap<u64, SurfaceConfig>,
}

impl Default for D2dRenderer {
    fn default() -> Self {
        Self::new_lazy(true)
    }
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
            bitmaps: BitmapStore::default(),
            #[cfg(windows)]
            next_id: 0,
            #[cfg(windows)]
            prefer_hardware,
            #[cfg(windows)]
            recreate_count: 0,
            #[cfg(windows)]
            pending_commit: false,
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

    /// Returns the number of currently uploaded GPU bitmaps.
    #[must_use]
    pub fn bitmap_count(&self) -> usize {
        #[cfg(windows)]
        {
            self.bitmaps.count()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    /// Returns total GPU pixel bytes tracked by the active bitmap store.
    #[must_use]
    pub fn bitmap_bytes(&self) -> usize {
        #[cfg(windows)]
        {
            self.bitmaps.total_bytes()
        }
        #[cfg(not(windows))]
        {
            0
        }
    }

    #[cfg(windows)]
    pub(crate) fn ensure_device(&mut self) -> Result<&D2dSharedDevice, UiError> {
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

    #[cfg(all(windows, test))]
    fn rebuild_all_surfaces(&mut self) -> Result<(), UiError> {
        rebuild_surfaces(
            &mut self.device,
            &mut self.surfaces,
            &mut self.fmt_cache,
            &mut self.bitmaps,
            self.prefer_hardware,
            &mut self.recreate_count,
        )
    }
}

#[cfg(all(windows, test))]
mod batch_tests;
#[cfg(all(windows, test))]
mod golden_m4_tests;
#[cfg(all(windows, test))]
mod golden_tests;
#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
