use super::*;
use deskr_ui_kit::{
    LayoutDirection, NativeSurfaceHandle, Rect, RendererBackend, SurfaceConfig, TextDirection,
    TextMeasurer, TextRequest, TextStyle,
};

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

#[test]
fn d2d_renderer_rejects_non_finite_dpi_and_font_size() {
    let mut renderer = D2dRenderer::new_lazy(false);
    for bad in [0.0, -96.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let cfg = SurfaceConfig {
            dpi: bad,
            ..SurfaceConfig::default()
        };
        assert!(matches!(
            renderer.create_surface(NativeSurfaceHandle(1), cfg),
            Err(UiError::InvalidMetric(_))
        ));
        assert!(matches!(
            renderer.resize_surface(1, 420, 320, bad),
            Err(UiError::InvalidMetric(_))
        ));
        let ok_req = TextRequest {
            text: "hello".to_owned(),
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

#[cfg(windows)]
#[test]
fn single_line_ellipsis_trims_long_ltr_and_arabic_to_bounds() {
    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    let narrow = Rect::new(10.0, 20.0, 80.0, 30.0);
    let ltr = TextRequest {
        text: "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM".to_owned(),
        bounds: narrow,
        style: TextStyle::default(),
        single_line: true,
    };
    let ltr_m = match renderer.measure_text(&ltr, 96.0) {
        Ok(m) => m,
        Err(err) => panic!("LTR single_line measure failed: {err}"),
    };
    assert_eq!(ltr_m.line_count, 1);
    assert!(
        ltr_m.width <= narrow.width + 1.0,
        "trimmed LTR width {} exceeded bounds {}",
        ltr_m.width,
        narrow.width
    );

    let rtl = TextRequest {
        text: "مرحبا deskr 2026 - الصناديق الذكية هذا نص عربي طويل جداً لا يلتف".to_owned(),
        bounds: narrow,
        style: TextStyle {
            direction: TextDirection::Rtl,
            locale: "ar".to_owned(),
            ..TextStyle::default()
        },
        single_line: true,
    };
    let rtl_m = match renderer.measure_text(&rtl, 96.0) {
        Ok(m) => m,
        Err(err) => panic!("RTL single_line measure failed: {err}"),
    };
    assert_eq!(rtl_m.line_count, 1);
    assert!(
        rtl_m.width <= narrow.width + 1.0,
        "trimmed RTL width {} exceeded bounds {}",
        rtl_m.width,
        narrow.width
    );
}

#[cfg(windows)]
#[test]
fn text_format_cache_stays_bounded_at_128_formats() {
    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    for i in 0..160u16 {
        let req = TextRequest {
            text: "cache".to_owned(),
            bounds: Rect::new(0.0, 0.0, 120.0, 24.0),
            style: TextStyle {
                font_size: 10.0 + f32::from(i) * 0.25,
                ..TextStyle::default()
            },
            single_line: i % 2 == 0,
        };
        assert!(renderer.measure_text(&req, 96.0).is_ok());
    }
    let (fmt_count, layout_count) = renderer.fmt_cache.cached_counts();
    assert!(fmt_count <= 128, "formats exceeded bound: {fmt_count}");
    assert!(
        layout_count <= 512,
        "layouts exceeded bound: {layout_count}"
    );
}

#[cfg(windows)]
fn create_warp_offscreen_dc(
    dev: &crate::device::D2dSharedDevice,
) -> (
    windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    windows::Win32::Graphics::Direct2D::ID2D1Bitmap1,
) {
    use std::mem::ManuallyDrop;
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

    // SAFETY: Creates an offscreen D2D device context on the WARP device.
    let dc_res = unsafe {
        dev._d2d_device
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
    };
    let Ok(dc) = dc_res else {
        panic!("CreateDeviceContext failed");
    };
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        colorContext: ManuallyDrop::new(None),
    };
    let size = D2D_SIZE_U {
        width: 32,
        height: 32,
    };
    let target_res = {
        // SAFETY: Creates an empty offscreen render target bitmap for `dc`.
        unsafe { dc.CreateBitmap(size, None, 0, &props) }
    };
    let Ok(target) = target_res else {
        panic!("CreateBitmap target failed");
    };
    (dc, target)
}

#[cfg(windows)]
fn render_ops_offscreen_warp_result(
    renderer: &mut D2dRenderer,
    ops: &[deskr_ui_kit::DrawOp],
) -> Result<(), UiError> {
    let Some(dev) = renderer.device.as_ref() else {
        panic!("device initialized");
    };
    let (dc, target) = create_warp_offscreen_dc(dev);
    // SAFETY: `dc` is bound to `target` and closed with `EndDraw` below.
    unsafe {
        dc.SetTarget(&target);
        dc.BeginDraw();
    }
    let draw_res = crate::draw::render_ops(
        &dc,
        &dev.dwrite_factory,
        &mut renderer.fmt_cache,
        &renderer.bitmaps,
        96.0,
        ops,
        windows_numerics::Matrix3x2::identity(),
    );
    // SAFETY: Ends the draw session opened above before checking result.
    let end_res = unsafe { dc.EndDraw(None, None) };
    assert!(end_res.is_ok(), "EndDraw failed: {end_res:?}");
    draw_res
}

#[cfg(windows)]
fn render_ops_offscreen_warp(renderer: &mut D2dRenderer, ops: &[deskr_ui_kit::DrawOp]) {
    let draw_res = render_ops_offscreen_warp_result(renderer, ops);
    assert!(draw_res.is_ok(), "render_ops failed: {draw_res:?}");
}

#[cfg(windows)]
#[test]
fn d2d_warp_bitmap_upload_destroy_epoch_and_validation() {
    use deskr_ui_kit::{BitmapPixelFormat, BitmapUpload, DrawOp};

    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    assert_eq!(renderer.bitmap_epoch(), 0);
    let bgra = vec![200u8; 8 * 8 * 4];
    let Ok(id1) = renderer.upload_bitmap(BitmapUpload {
        width: 8,
        height: 8,
        stride: 32,
        format: BitmapPixelFormat::Bgra8Premul,
        dpi: 96.0,
        pixels: &bgra,
    }) else {
        panic!("BGRA upload failed");
    };
    let Ok(id2) = renderer.upload_bitmap(BitmapUpload {
        width: 4,
        height: 4,
        stride: 16,
        format: BitmapPixelFormat::Rgba8Premul,
        dpi: 144.0,
        pixels: &bgra[..64],
    }) else {
        panic!("RGBA upload failed");
    };
    assert_eq!(renderer.bitmap_count(), 2);
    assert_eq!(renderer.bitmap_bytes(), 8 * 8 * 4 + 4 * 4 * 4);
    let ops = [
        DrawOp::DrawBitmap {
            bitmap: id1,
            dest: Rect::new(0.0, 0.0, 8.0, 8.0),
            opacity: 1.0,
        },
        DrawOp::DrawBitmap {
            bitmap: id2,
            dest: Rect::new(10.0, 10.0, 12.0, 12.0),
            opacity: 0.75,
        },
    ];
    render_ops_offscreen_warp(&mut renderer, &ops);
    assert!(renderer.destroy_bitmap(id1).is_ok());
    assert_eq!(renderer.bitmap_count(), 1);
    assert!(matches!(
        renderer.destroy_bitmap(id1),
        Err(UiError::BitmapNotFound(_))
    ));
    assert!(renderer.rebuild_all_surfaces().is_ok());
    assert_eq!(renderer.bitmap_epoch(), 1);
    assert_eq!(renderer.bitmap_count(), 0);
}

#[cfg(windows)]
#[test]
fn d2d_warp_rejects_invalid_bitmap_uploads() {
    use deskr_ui_kit::{BitmapPixelFormat, BitmapUpload};

    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    let bgra = vec![200u8; 8 * 8 * 4];
    for bad in [
        BitmapUpload {
            width: 0,
            height: 8,
            stride: 32,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &bgra,
        },
        BitmapUpload {
            width: 8,
            height: 8,
            stride: 16,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &bgra,
        },
        BitmapUpload {
            width: 8,
            height: 8,
            stride: 32,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 0.0,
            pixels: &bgra,
        },
        BitmapUpload {
            width: 8,
            height: 8,
            stride: 32,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &bgra[..32],
        },
    ] {
        assert!(matches!(
            renderer.upload_bitmap(bad),
            Err(UiError::InvalidMetric(_))
        ));
    }
}

#[cfg(windows)]
#[test]
fn draw_bitmap_reports_bitmap_not_found_even_when_zero_opacity_or_zero_size() {
    use deskr_ui_kit::{BitmapId, DrawOp};

    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    for (dest, opacity) in [
        (Rect::new(0.0, 0.0, 16.0, 16.0), 0.0),
        (Rect::new(0.0, 0.0, 0.0, 16.0), 1.0),
    ] {
        let res = render_ops_offscreen_warp_result(
            &mut renderer,
            &[DrawOp::DrawBitmap {
                bitmap: BitmapId(999_999),
                dest,
                opacity,
            }],
        );
        assert!(matches!(res, Err(UiError::BitmapNotFound(999_999))));
    }
}

#[cfg(windows)]
#[test]
fn deferred_frame_and_commit_batch_behavior() {
    let mut renderer = match D2dRenderer::new_warp() {
        Ok(r) => r,
        Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
    };
    assert!(!renderer.pending_commit);
    assert!(renderer.commit_batch().is_ok());
    let scene = deskr_ui_kit::FrameScene::with_capacity(64.0, 64.0, LayoutDirection::Ltr, 0);
    assert!(matches!(
        renderer.render_frame_deferred(999, &scene),
        Err(UiError::SurfaceNotFound(999))
    ));
    assert!(!renderer.pending_commit);
}
