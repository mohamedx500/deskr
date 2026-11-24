//! Per-window DirectComposition target, visual, and `IDCompositionVirtualSurface`.

use std::collections::BTreeMap;
use std::time::Instant;

use deskr_ui_kit::{FrameScene, FrameStats, NativeSurfaceHandle, SurfaceConfig, UiError};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1DeviceContext};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionTarget, IDCompositionVirtualSurface, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows_numerics::Matrix3x2;

use crate::bitmap::BitmapStore;
use crate::device::{D2dSharedDevice, is_device_lost_error};
use crate::draw::render_ops;
use crate::text::TextFormatCache;

/// Error tagged with device-loss status so the renderer can rebuild surfaces transparently.
pub(crate) enum SurfaceRenderErr {
    DeviceLost(String),
    Other(UiError),
}

impl SurfaceRenderErr {
    pub(crate) fn into_ui_error(self) -> UiError {
        match self {
            Self::DeviceLost(msg) => UiError::Backend(format!("device lost: {msg}")),
            Self::Other(err) => err,
        }
    }
}

impl From<UiError> for SurfaceRenderErr {
    fn from(value: UiError) -> Self {
        Self::Other(value)
    }
}

pub(crate) struct D2dCompSurface {
    pub(crate) handle: NativeSurfaceHandle,
    pub(crate) config: SurfaceConfig,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual2,
    surface: IDCompositionVirtualSurface,
}

impl D2dCompSurface {
    pub(crate) fn create(
        device: &D2dSharedDevice,
        handle: NativeSurfaceHandle,
        config: SurfaceConfig,
    ) -> Result<Self, UiError> {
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
        let hwnd = HWND(handle.0 as *mut std::ffi::c_void);
        let alpha = if config.premultiplied_alpha {
            DXGI_ALPHA_MODE_PREMULTIPLIED
        } else {
            DXGI_ALPHA_MODE_IGNORE
        };
        // SAFETY: `hwnd` is a valid top-level window handle; `topmost=false` preserves `HWND_BOTTOM`.
        let target = unsafe { device.dcomp_device.CreateTargetForHwnd(hwnd, false) }
            .map_err(|e| UiError::Backend(format!("CreateTargetForHwnd: {e}")))?;
        // SAFETY: Creates a visual bound to `target`.
        let visual = unsafe { device.dcomp_device.CreateVisual() }
            .map_err(|e| UiError::Backend(format!("CreateVisual: {e}")))?;
        // SAFETY: Allocates a retained BGRA8 virtual surface with requested alpha mode.
        let surface = unsafe {
            device.dcomp_device.CreateVirtualSurface(
                config.width,
                config.height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                alpha,
            )
        }
        .map_err(|e| UiError::Backend(format!("CreateVirtualSurface: {e}")))?;
        // SAFETY: Attaches `surface` to `visual`, binds `visual` as `target` root, and commits.
        unsafe {
            visual
                .SetContent(&surface)
                .map_err(|e| UiError::Backend(format!("SetContent: {e}")))?;
            target
                .SetRoot(&visual)
                .map_err(|e| UiError::Backend(format!("SetRoot: {e}")))?;
            device
                .dcomp_device
                .Commit()
                .map_err(|e| UiError::Backend(format!("DComp Commit: {e}")))?;
        }
        Ok(Self {
            handle,
            config,
            _target: target,
            _visual: visual,
            surface,
        })
    }

    pub(crate) fn resize(
        &mut self,
        device: &D2dSharedDevice,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<(), SurfaceRenderErr> {
        if width == 0 || height == 0 || !dpi.is_finite() || dpi <= 0.0 {
            return Err(SurfaceRenderErr::Other(UiError::InvalidMetric(
                "surface dimensions and dpi must be finite and positive",
            )));
        }
        if width != self.config.width || height != self.config.height {
            // SAFETY: Resizes the retained `IDCompositionVirtualSurface` and commits.
            unsafe { self.surface.Resize(width, height) }.map_err(map_dcomp_err)?;
            // SAFETY: Commits resized surface state to DWM.
            unsafe { device.dcomp_device.Commit() }.map_err(map_dcomp_err)?;
        }
        self.config.width = width;
        self.config.height = height;
        self.config.dpi = dpi;
        Ok(())
    }

    pub(crate) fn render_frame(
        &mut self,
        device: &D2dSharedDevice,
        fmt_cache: &mut TextFormatCache,
        bitmaps: &BitmapStore,
        scene: &FrameScene,
    ) -> Result<FrameStats, SurfaceRenderErr> {
        let dirty_px = match compute_dirty_rect_px(scene, &self.config) {
            DirtyPx::Full => None,
            DirtyPx::Rect(r) => Some(r),
            DirtyPx::Empty => return Ok(FrameStats::default()),
        };
        let t_encode = Instant::now();
        draw_into_surface(
            &self.surface,
            device,
            fmt_cache,
            bitmaps,
            &self.config,
            scene,
            dirty_px.as_ref(),
        )?;
        let encode_us = t_encode.elapsed().as_micros() as u64;

        let t_commit = Instant::now();
        // SAFETY: Commits updated surface visual tree atomically to DWM.
        unsafe { device.dcomp_device.Commit() }.map_err(map_dcomp_err)?;
        let commit_us = t_commit.elapsed().as_micros() as u64;

        let dirty_area_px = dirty_px.map_or_else(
            || u64::from(self.config.width) * u64::from(self.config.height),
            |r| {
                u64::from((r.right - r.left).max(0) as u32)
                    * u64::from((r.bottom - r.top).max(0) as u32)
            },
        );
        Ok(FrameStats {
            encode_us,
            commit_us,
            ops_rendered: scene.ops.len(),
            dirty_area_px,
        })
    }
}

fn draw_into_surface(
    surface: &IDCompositionVirtualSurface,
    device: &D2dSharedDevice,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &BitmapStore,
    cfg: &SurfaceConfig,
    scene: &FrameScene,
    dirty_px: Option<&RECT>,
) -> Result<(), SurfaceRenderErr> {
    let mut offset = POINT::default();
    let dirty_ptr = dirty_px.map(|r| &raw const *r);
    let dc: ID2D1DeviceContext = {
        // SAFETY: `BeginDraw` returns an active `ID2D1DeviceContext`; never call nested `dc.BeginDraw`.
        unsafe { surface.BeginDraw(dirty_ptr, &raw mut offset) }
    }
    .map_err(map_dcomp_err)?;

    let dpi = cfg.dpi;
    let dip_scale = 96.0 / dpi;
    let origin_x = dirty_px.map_or(0, |r| r.left);
    let origin_y = dirty_px.map_or(0, |r| r.top);
    let base_transform = Matrix3x2::translation(
        (offset.x - origin_x) as f32 * dip_scale,
        (offset.y - origin_y) as f32 * dip_scale,
    );
    let clear_color = D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    // SAFETY: `dc` is active for this `BeginDraw`/`EndDraw` bracket.
    unsafe {
        dc.SetDpi(dpi, dpi);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.SetTransform(&base_transform);
        dc.Clear(Some(&clear_color));
    }

    let draw_res = render_ops(
        &dc,
        &device.dwrite_factory,
        fmt_cache,
        bitmaps,
        dpi,
        &scene.ops,
        base_transform,
    );
    // SAFETY: Reset transform and drop `dc` before `IDCompositionSurface::EndDraw`.
    unsafe { dc.SetTransform(&Matrix3x2::identity()) };
    drop(dc);

    // SAFETY: Always close the surface draw session opened by `BeginDraw`.
    let end_res = unsafe { surface.EndDraw() }.map_err(map_dcomp_err);
    draw_res?;
    end_res
}

enum DirtyPx {
    Full,
    Empty,
    Rect(RECT),
}

fn compute_dirty_rect_px(scene: &FrameScene, cfg: &SurfaceConfig) -> DirtyPx {
    let Some(dirty) = scene.dirty_rect else {
        return DirtyPx::Full;
    };
    let scale = cfg.dpi / 96.0;
    let w = cfg.width as i32;
    let h = cfg.height as i32;
    let left = ((dirty.x * scale).floor() as i32).clamp(0, w);
    let top = ((dirty.y * scale).floor() as i32).clamp(0, h);
    let right = ((dirty.right() * scale).ceil() as i32).clamp(left, w);
    let bottom = ((dirty.bottom() * scale).ceil() as i32).clamp(top, h);
    if right <= left || bottom <= top {
        DirtyPx::Empty
    } else {
        DirtyPx::Rect(RECT {
            left,
            top,
            right,
            bottom,
        })
    }
}

fn map_dcomp_err(err: windows::core::Error) -> SurfaceRenderErr {
    if is_device_lost_error(&err) {
        SurfaceRenderErr::DeviceLost(err.to_string())
    } else {
        SurfaceRenderErr::Other(UiError::Backend(format!("DirectComposition: {err}")))
    }
}

pub(crate) fn rebuild_surfaces(
    device: &mut Option<D2dSharedDevice>,
    surfaces: &mut BTreeMap<u64, D2dCompSurface>,
    fmt_cache: &mut TextFormatCache,
    bitmaps: &mut BitmapStore,
    prefer_hardware: bool,
    recreate_count: &mut u32,
) -> Result<(), UiError> {
    let specs: Vec<(u64, NativeSurfaceHandle, SurfaceConfig)> = surfaces
        .iter()
        .map(|(&id, s)| (id, s.handle, s.config))
        .collect();
    surfaces.clear();
    fmt_cache.clear();
    bitmaps.on_device_lost_rebuild();
    let new_dev = D2dSharedDevice::new(prefer_hardware)?;
    *recreate_count = recreate_count.saturating_add(1);
    for (id, handle, cfg) in specs {
        let rebuilt = D2dCompSurface::create(&new_dev, handle, cfg)?;
        surfaces.insert(id, rebuilt);
    }
    *device = Some(new_dev);
    Ok(())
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
) -> Result<(), UiError> {
    let dev = device
        .as_ref()
        .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
    let surf = surfaces
        .get_mut(&surface_id)
        .ok_or(UiError::SurfaceNotFound(surface_id))?;
    match surf.resize(dev, width, height, dpi) {
        Ok(()) => Ok(()),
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
) -> Result<FrameStats, UiError> {
    let first = {
        let dev = device
            .as_ref()
            .ok_or_else(|| UiError::Backend("D2D shared device unavailable".into()))?;
        surfaces
            .get_mut(&surface_id)
            .ok_or(UiError::SurfaceNotFound(surface_id))?
            .render_frame(dev, fmt_cache, bitmaps, scene)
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
                .render_frame(dev, fmt_cache, bitmaps, scene)
                .map_err(SurfaceRenderErr::into_ui_error)
        }
        Err(SurfaceRenderErr::Other(e)) => Err(e),
    }
}
