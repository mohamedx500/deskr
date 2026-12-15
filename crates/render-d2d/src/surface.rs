//! Per-window DirectComposition target, clipped visual, and dense `IDCompositionSurface`.

use std::time::Instant;

use deskr_ui_kit::{FrameScene, FrameStats, NativeSurfaceHandle, SurfaceConfig, UiError};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionEffectGroup, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2,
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
    visual: IDCompositionVisual2,
    surface: IDCompositionSurface,
    pub(crate) effect_group: Option<IDCompositionEffectGroup>,
    pub(crate) last_opacity: f32,
    initialized: bool,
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
        // SAFETY: `hwnd` is a valid top-level window handle; `topmost=false` preserves `HWND_BOTTOM`.
        let target = unsafe { device.dcomp_device.CreateTargetForHwnd(hwnd, false) }
            .map_err(|e| UiError::Backend(format!("CreateTargetForHwnd: {e}")))?;
        // SAFETY: Creates a visual bound to `target`.
        let visual = unsafe { device.dcomp_device.CreateVisual() }
            .map_err(|e| UiError::Backend(format!("CreateVisual: {e}")))?;
        let surface = create_dense_surface(
            device,
            config.width,
            config.height,
            config.premultiplied_alpha,
        )
        .map_err(SurfaceRenderErr::into_ui_error)?;
        let clip = visual_clip_rect(config.width, config.height);
        // SAFETY: Attaches dense `surface` to `visual`, clips strictly to bounds, and commits.
        unsafe {
            visual
                .SetContent(&surface)
                .map_err(|e| UiError::Backend(format!("SetContent: {e}")))?;
            visual
                .SetClip2(&clip)
                .map_err(|e| UiError::Backend(format!("SetClip2: {e}")))?;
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
            visual,
            surface,
            effect_group: None,
            last_opacity: 1.0,
            initialized: false,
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
        if op >= 1.0 - 1e-3 {
            if self.effect_group.take().is_some() {
                // SAFETY: Detaches idle effect group at full opacity so DWM avoids an extra pass.
                unsafe { self.visual.SetEffect(None) }.map_err(map_dcomp_err)?;
            }
            self.last_opacity = 1.0;
            return Ok(true);
        }
        if self.effect_group.is_none() {
            let group = {
                // SAFETY: Creates a DComp effect group on the shared device for `visual`.
                unsafe { device.dcomp_device.CreateEffectGroup() }
            }
            .map_err(map_dcomp_err)?;
            // SAFETY: `visual` and `group` are live DComp objects on this thread.
            unsafe { self.visual.SetEffect(&group) }.map_err(map_dcomp_err)?;
            self.effect_group = Some(group);
        }
        if let Some(ref group) = self.effect_group {
            // SAFETY: `group` is a live `IDCompositionEffectGroup` attached to `visual`.
            unsafe { group.SetOpacity2(op) }.map_err(map_dcomp_err)?;
        }
        self.last_opacity = op;
        Ok(true)
    }

    /// Reallocates the dense `IDCompositionSurface` when pixel bounds change, deferring DComp
    /// `Commit()` until the freshly painted frame is ready so DWM never sees uninitialized tiles.
    pub(crate) fn resize(
        &mut self,
        device: &D2dSharedDevice,
        width: u32,
        height: u32,
        dpi: f32,
    ) -> Result<bool, SurfaceRenderErr> {
        if width == 0 || height == 0 || !dpi.is_finite() || dpi <= 0.0 {
            return Err(SurfaceRenderErr::Other(UiError::InvalidMetric(
                "surface dimensions and dpi must be finite and positive",
            )));
        }
        let dims_changed = width != self.config.width || height != self.config.height;
        if dims_changed {
            let new_surface =
                create_dense_surface(device, width, height, self.config.premultiplied_alpha)?;
            let clip = visual_clip_rect(width, height);
            // SAFETY: Swaps visual content to the new exact-sized dense surface and updates clip;
            // caller commits atomically after drawing the next frame.
            unsafe {
                self.visual
                    .SetContent(&new_surface)
                    .map_err(map_dcomp_err)?;
                self.visual.SetClip2(&clip).map_err(map_dcomp_err)?;
            }
            self.surface = new_surface;
            self.initialized = false;
        }
        self.config.width = width;
        self.config.height = height;
        self.config.dpi = dpi;
        Ok(dims_changed)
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
            DirtyPx::Rect(r) if self.initialized => Some(r),
            DirtyPx::Rect(_) => None,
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
        self.initialized = true;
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

fn create_dense_surface(
    device: &D2dSharedDevice,
    width: u32,
    height: u32,
    premultiplied_alpha: bool,
) -> Result<IDCompositionSurface, SurfaceRenderErr> {
    let alpha = if premultiplied_alpha {
        DXGI_ALPHA_MODE_PREMULTIPLIED
    } else {
        DXGI_ALPHA_MODE_IGNORE
    };
    // SAFETY: Allocates an exact-sized dense BGRA8 DirectComposition surface.
    unsafe {
        device
            .dcomp_device
            .CreateSurface(width, height, DXGI_FORMAT_B8G8R8A8_UNORM, alpha)
    }
    .map_err(map_dcomp_err)
}

fn visual_clip_rect(width: u32, height: u32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: width as f32,
        bottom: height as f32,
    }
}

fn compute_draw_transform_and_clip(
    offset: POINT,
    cfg: &SurfaceConfig,
    dirty_px: Option<&RECT>,
) -> (Matrix3x2, D2D_RECT_F) {
    let dip_scale = 96.0 / cfg.dpi;
    let (origin_x, origin_y, right_px, bottom_px) = dirty_px
        .map_or((0, 0, cfg.width as i32, cfg.height as i32), |r| {
            (r.left, r.top, r.right, r.bottom)
        });
    let base_transform = Matrix3x2::translation(
        (offset.x - origin_x) as f32 * dip_scale,
        (offset.y - origin_y) as f32 * dip_scale,
    );
    let clip_dip = D2D_RECT_F {
        left: origin_x as f32 * dip_scale,
        top: origin_y as f32 * dip_scale,
        right: right_px as f32 * dip_scale,
        bottom: bottom_px as f32 * dip_scale,
    };
    (base_transform, clip_dip)
}

fn draw_into_surface(
    surface: &IDCompositionSurface,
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

    let (base_transform, surface_clip_dip) = compute_draw_transform_and_clip(offset, cfg, dirty_px);
    let clear_color = D2D1_COLOR_F {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    // SAFETY: `dc` is active for this `BeginDraw`/`EndDraw` bracket; outer aliased clip strictly
    // guards neighboring slots in DComp's shared atlas texture from any primitive/clear bleed.
    unsafe {
        dc.SetDpi(cfg.dpi, cfg.dpi);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.SetTransform(&base_transform);
        dc.PushAxisAlignedClip(&surface_clip_dip, D2D1_ANTIALIAS_MODE_ALIASED);
        dc.Clear(Some(&clear_color));
    }

    let draw_res = render_ops(
        &dc,
        &device.dwrite_factory,
        fmt_cache,
        bitmaps,
        cfg.dpi,
        &scene.ops,
        base_transform,
    );
    // SAFETY: Pop outer clip, reset transform, and drop `dc` before `IDCompositionSurface::EndDraw`.
    unsafe {
        dc.PopAxisAlignedClip();
        dc.SetTransform(&Matrix3x2::identity());
    }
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
