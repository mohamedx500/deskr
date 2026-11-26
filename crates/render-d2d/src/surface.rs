//! Per-window DirectComposition target, visual, and `IDCompositionVirtualSurface`.

use std::time::Instant;

use deskr_ui_kit::{FrameScene, FrameStats, NativeSurfaceHandle, SurfaceConfig, UiError};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1DeviceContext};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionEffectGroup, IDCompositionTarget, IDCompositionVirtualSurface,
    IDCompositionVisual2,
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
    effect_group: Option<IDCompositionEffectGroup>,
    pub(crate) last_opacity: f32,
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
            effect_group: None,
            last_opacity: 1.0,
        })
    }

    pub(crate) fn set_opacity(
        &mut self,
        device: &D2dSharedDevice,
        opacity: f32,
    ) -> Result<bool, SurfaceRenderErr> {
        let op = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if (self.last_opacity - op).abs() < 1e-3 {
            return Ok(false);
        }
        if self.effect_group.is_none() {
            let group = {
                // SAFETY: Creates a DComp effect group on the shared device for `_visual`.
                unsafe { device.dcomp_device.CreateEffectGroup() }
            }
            .map_err(map_dcomp_err)?;
            // SAFETY: `_visual` and `group` are live DComp objects on this thread.
            unsafe { self._visual.SetEffect(&group) }.map_err(map_dcomp_err)?;
            self.effect_group = Some(group);
        }
        if let Some(ref group) = self.effect_group {
            // SAFETY: `group` is a live `IDCompositionEffectGroup` attached to `_visual`.
            unsafe { group.SetOpacity2(op) }.map_err(map_dcomp_err)?;
        }
        self.last_opacity = op;
        Ok(true)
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
        commit: bool,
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

        let commit_us = if commit {
            let t_commit = Instant::now();
            // SAFETY: Commits updated surface visual tree atomically to DWM.
            unsafe { device.dcomp_device.Commit() }.map_err(map_dcomp_err)?;
            t_commit.elapsed().as_micros() as u64
        } else {
            0
        };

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

pub(crate) fn map_dcomp_err(err: windows::core::Error) -> SurfaceRenderErr {
    if is_device_lost_error(&err) {
        SurfaceRenderErr::DeviceLost(err.to_string())
    } else {
        SurfaceRenderErr::Other(UiError::Backend(format!("DirectComposition: {err}")))
    }
}
