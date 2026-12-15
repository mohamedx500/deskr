//! Device-loss recovery and retry wrappers for DirectComposition surfaces.

use std::collections::BTreeMap;

use deskr_ui_kit::{FrameScene, FrameStats, NativeSurfaceHandle, SurfaceConfig, UiError};

use crate::bitmap::BitmapStore;
use crate::device::D2dSharedDevice;
use crate::surface::{D2dCompSurface, SurfaceRenderErr, map_dcomp_err};
use crate::text::TextFormatCache;

pub(crate) fn rebuild_surfaces(
    device: &mut Option<D2dSharedDevice>,
    surfaces: &mut BTreeMap<u64, D2dCompSurface>,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &mut BitmapStore,
    prefer_hardware: bool,
    recreate_count: &mut u32,
) -> Result<(), UiError> {
    let specs: Vec<(u64, NativeSurfaceHandle, SurfaceConfig, f32)> = surfaces
        .iter()
        .map(|(&id, s)| (id, s.handle, s.config, s.last_opacity))
        .collect();
    surfaces.clear();
    fmt_cache.clear();
    bitmaps.on_device_lost_rebuild();
    let new_dev = D2dSharedDevice::new(prefer_hardware)?;
    *recreate_count = recreate_count.saturating_add(1);
    for (id, handle, cfg, opacity) in specs {
        let mut rebuilt = D2dCompSurface::create(&new_dev, handle, cfg)?;
        if (opacity - 1.0).abs() >= 1e-3 {
            let _ = rebuilt.set_opacity(&new_dev, opacity);
        }
        surfaces.insert(id, rebuilt);
    }
    *device = Some(new_dev);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn set_surface_opacity_with_retry(
    device: &mut Option<D2dSharedDevice>,
    surfaces: &mut BTreeMap<u64, D2dCompSurface>,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &mut BitmapStore,
    prefer_hardware: bool,
    recreate_count: &mut u32,
    surface_id: u64,
    opacity: f32,
) -> Result<bool, UiError> {
    let dev = device
        .as_ref()
        .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
    let surf = surfaces
        .get_mut(&surface_id)
        .ok_or(UiError::SurfaceNotFound(surface_id))?;
    match surf.set_opacity(dev, opacity) {
        Ok(changed) => Ok(changed),
        Err(SurfaceRenderErr::DeviceLost(_)) => {
            rebuild_surfaces(
                device,
                surfaces,
                fmt_cache,
                bitmaps,
                prefer_hardware,
                recreate_count,
            )?;
            let dev = device
                .as_ref()
                .ok_or_else(|| UiError::Backend("device unavailable".into()))?;
            surfaces
                .get_mut(&surface_id)
                .ok_or(UiError::SurfaceNotFound(surface_id))?
                .set_opacity(dev, opacity)
                .map_err(SurfaceRenderErr::into_ui_error)
        }
        Err(SurfaceRenderErr::Other(e)) => Err(e),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resize_surface_with_retry(
    device: &mut Option<D2dSharedDevice>,
    surfaces: &mut BTreeMap<u64, D2dCompSurface>,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &mut BitmapStore,
    prefer_hardware: bool,
    recreate_count: &mut u32,
    surface_id: u64,
    width: u32,
    height: u32,
    dpi: f32,
) -> Result<bool, UiError> {
    let dev = device
        .as_ref()
        .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
    let surf = surfaces
        .get_mut(&surface_id)
        .ok_or(UiError::SurfaceNotFound(surface_id))?;
    match surf.resize(dev, width, height, dpi) {
        Ok(changed) => Ok(changed),
        Err(SurfaceRenderErr::DeviceLost(_)) => {
            rebuild_surfaces(
                device,
                surfaces,
                fmt_cache,
                bitmaps,
                prefer_hardware,
                recreate_count,
            )?;
            let dev = device
                .as_ref()
                .ok_or_else(|| UiError::Backend("device unavailable".into()))?;
            surfaces
                .get_mut(&surface_id)
                .ok_or(UiError::SurfaceNotFound(surface_id))?
                .resize(dev, width, height, dpi)
                .map_err(SurfaceRenderErr::into_ui_error)
        }
        Err(SurfaceRenderErr::Other(e)) => Err(e),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_frame_with_retry(
    device: &mut Option<D2dSharedDevice>,
    surfaces: &mut BTreeMap<u64, D2dCompSurface>,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &mut BitmapStore,
    prefer_hardware: bool,
    recreate_count: &mut u32,
    surface_id: u64,
    scene: &FrameScene,
    commit: bool,
) -> Result<FrameStats, UiError> {
    let first = {
        let dev = device
            .as_ref()
            .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
        surfaces
            .get_mut(&surface_id)
            .ok_or(UiError::SurfaceNotFound(surface_id))?
            .render_frame(dev, fmt_cache, bitmaps, scene, commit)
    };
    match first {
        Ok(stats) => Ok(stats),
        Err(SurfaceRenderErr::DeviceLost(_)) => {
            rebuild_surfaces(
                device,
                surfaces,
                fmt_cache,
                bitmaps,
                prefer_hardware,
                recreate_count,
            )?;
            let dev = device
                .as_ref()
                .ok_or_else(|| UiError::Backend("device unavailable".into()))?;
            surfaces
                .get_mut(&surface_id)
                .ok_or(UiError::SurfaceNotFound(surface_id))?
                .render_frame(dev, fmt_cache, bitmaps, scene, commit)
                .map_err(SurfaceRenderErr::into_ui_error)
        }
        Err(SurfaceRenderErr::Other(e)) => Err(e),
    }
}

pub(crate) fn commit_batch_with_retry(
    device: &mut Option<D2dSharedDevice>,
    surfaces: &mut BTreeMap<u64, D2dCompSurface>,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &mut BitmapStore,
    prefer_hardware: bool,
    recreate_count: &mut u32,
) -> Result<(), UiError> {
    let Some(dev) = device.as_ref() else {
        return Ok(());
    };
    // SAFETY: Commits all pending deferred surface updates in a single DComp batch.
    let first = unsafe { dev.dcomp_device.Commit() }.map_err(map_dcomp_err);
    match first {
        Ok(()) => Ok(()),
        Err(SurfaceRenderErr::DeviceLost(_)) => rebuild_surfaces(
            device,
            surfaces,
            fmt_cache,
            bitmaps,
            prefer_hardware,
            recreate_count,
        ),
        Err(SurfaceRenderErr::Other(e)) => Err(e),
    }
}
