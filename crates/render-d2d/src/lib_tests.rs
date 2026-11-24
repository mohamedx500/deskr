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
