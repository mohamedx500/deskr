//! Offscreen Direct2D WARP/hardware bitmap target rendering + CPU staging readback (`M4`).

use std::mem::ManuallyDrop;

use deskr_ui_kit::{FrameScene, UiError};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_MAP_OPTIONS_READ,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_numerics::Matrix3x2;

use crate::D2dRenderer;

impl D2dRenderer {
    /// Renders `scene` into an offscreen premultiplied `BGRA8` target at `dpi` and returns `(width_px, height_px, bgra_bytes)`.
    pub fn render_scene_offscreen_bgra(
        &mut self,
        scene: &FrameScene,
        dpi: f32,
    ) -> Result<(u32, u32, Vec<u8>), UiError> {
        self.ensure_device()?;
        let dev = self
            .device
            .as_ref()
            .ok_or_else(|| UiError::Backend("missing D2D device".into()))?;
        let eff_dpi = dpi.max(48.0);
        let scale = eff_dpi / 96.0;
        let w = (scene.width * scale).round().max(1.0) as u32;
        let h = (scene.height * scale).round().max(1.0) as u32;
        let pixel_format = D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        };
        let target_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: pixel_format,
            dpiX: eff_dpi,
            dpiY: eff_dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
            colorContext: ManuallyDrop::new(None),
        };
        let size = D2D_SIZE_U {
            width: w,
            height: h,
        };
        // SAFETY: Creates an offscreen D2D device context on the initialized D2D device.
        let dc = unsafe {
            dev._d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        }
        .map_err(|e| UiError::Backend(format!("CreateDeviceContext: {e}")))?;
        // SAFETY: Allocates offscreen `ID2D1Bitmap1` target of `size`.
        let target: ID2D1Bitmap1 = unsafe { dc.CreateBitmap(size, None, 0, &target_props) }
            .map_err(|e| UiError::Backend(format!("CreateBitmap target: {e}")))?;
        draw_to_offscreen_target(
            &dc,
            &target,
            &dev.dwrite_factory,
            &mut self.fmt_cache,
            &self.bitmaps,
            eff_dpi,
            scene,
        )?;
        let out = readback_offscreen_bgra(&dc, &target, size, pixel_format, eff_dpi)?;
        Ok((w, h, out))
    }
}

fn draw_to_offscreen_target(
    dc: &ID2D1DeviceContext,
    target: &ID2D1Bitmap1,
    dwrite: &windows::Win32::Graphics::DirectWrite::IDWriteFactory,
    fmt_cache: &mut crate::text::TextFormatCache,
    bitmaps: &crate::bitmap::BitmapStore,
    dpi: f32,
    scene: &FrameScene,
) -> Result<(), UiError> {
    // SAFETY: Binds `target`, configures DPI + grayscale AA, and begins drawing.
    unsafe {
        dc.SetTarget(target);
        dc.SetDpi(dpi, dpi);
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.BeginDraw();
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
    }
    let res = crate::draw::render_ops(
        dc,
        dwrite,
        fmt_cache,
        bitmaps,
        dpi,
        &scene.ops,
        Matrix3x2::identity(),
    );
    // SAFETY: Pairs with `BeginDraw` above regardless of `render_ops` outcome.
    let end_res = unsafe { dc.EndDraw(None, None) };
    res?;
    end_res.map_err(|e| UiError::Backend(format!("EndDraw offscreen: {e}")))
}

fn readback_offscreen_bgra(
    dc: &ID2D1DeviceContext,
    target: &ID2D1Bitmap1,
    size: D2D_SIZE_U,
    pixel_format: D2D1_PIXEL_FORMAT,
    dpi: f32,
) -> Result<Vec<u8>, UiError> {
    let read_props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: pixel_format,
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
        colorContext: ManuallyDrop::new(None),
    };
    // SAFETY: Allocates CPU-readable staging bitmap matching `size`.
    let staging: ID2D1Bitmap1 = unsafe { dc.CreateBitmap(size, None, 0, &read_props) }
        .map_err(|e| UiError::Backend(format!("CreateBitmap staging: {e}")))?;
    // SAFETY: Copies GPU/WARP target pixels into `staging`.
    unsafe { staging.CopyFromBitmap(None, target, None) }
        .map_err(|e| UiError::Backend(format!("CopyFromBitmap: {e}")))?;
    // SAFETY: Maps `staging` for readback and unmaps immediately after row copy.
    let mapped = unsafe { staging.Map(D2D1_MAP_OPTIONS_READ) }
        .map_err(|e| UiError::Backend(format!("staging Map: {e}")))?;
    let (w, h) = (size.width, size.height);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for row in 0..h {
        let src_off = (row * mapped.pitch) as usize;
        let dst_off = (row * w * 4) as usize;
        let src_row =
            // SAFETY: `mapped.bits` is valid for `h * mapped.pitch` bytes while mapped.
            unsafe { std::slice::from_raw_parts(mapped.bits.add(src_off), (w * 4) as usize) };
        out[dst_off..dst_off + (w * 4) as usize].copy_from_slice(src_row);
    }
    // SAFETY: Pairs with `staging.Map`.
    unsafe { staging.Unmap() }.map_err(|e| UiError::Backend(format!("staging Unmap: {e}")))?;
    Ok(out)
}
