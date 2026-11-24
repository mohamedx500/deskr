use super::*;
use crate::LayoutDirection;
use crate::geometry::Rect;
use crate::scene::DrawOp;
use crate::text::TextStyle;

#[test]
fn noop_renderer_tracks_surface_lifecycle() {
    let mut renderer = NoopRenderer::default();
    let id = match renderer.create_surface(NativeSurfaceHandle(1), SurfaceConfig::default()) {
        Ok(id) => id,
        Err(err) => panic!("create_surface failed: {err}"),
    };
    assert!(renderer.resize_surface(id, 840, 640, 192.0).is_ok());

    let mut scene = FrameScene::with_capacity(420.0, 320.0, LayoutDirection::Ltr, 4);
    scene.dirty_rect = Some(Rect::new(0.0, 0.0, 100.0, 50.0));
    let stats = match renderer.render_frame(id, &scene) {
        Ok(s) => s,
        Err(err) => panic!("render_frame failed: {err}"),
    };
    assert_eq!(stats.dirty_area_px, 20_000);
    assert!(renderer.destroy_surface(id).is_ok());
    assert!(matches!(
        renderer.destroy_surface(id),
        Err(UiError::SurfaceNotFound(_))
    ));
}

#[test]
fn noop_renderer_rejects_non_finite_or_non_positive_dpi_and_font_size() {
    let mut renderer = NoopRenderer::default();
    let valid_id = match renderer.create_surface(NativeSurfaceHandle(1), SurfaceConfig::default()) {
        Ok(id) => id,
        Err(err) => panic!("create_surface failed: {err}"),
    };

    for bad in [0.0, -96.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let cfg = SurfaceConfig {
            dpi: bad,
            ..SurfaceConfig::default()
        };
        assert!(matches!(
            renderer.create_surface(NativeSurfaceHandle(2), cfg),
            Err(UiError::InvalidMetric(_))
        ));
        assert!(matches!(
            renderer.resize_surface(valid_id, 420, 320, bad),
            Err(UiError::InvalidMetric(_))
        ));
        let ok_req = TextRequest {
            text: "test".to_owned(),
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

#[test]
fn noop_renderer_bitmap_upload_destroy_and_epoch() {
    let mut renderer = NoopRenderer::default();
    assert_eq!(renderer.bitmap_epoch(), 0);
    let pixels = vec![255u8; 4 * 4 * 4];
    let bmp_id = match renderer.upload_bitmap(BitmapUpload {
        width: 4,
        height: 4,
        stride: 16,
        format: BitmapPixelFormat::Bgra8Premul,
        dpi: 96.0,
        pixels: &pixels,
    }) {
        Ok(id) => id,
        Err(err) => panic!("upload_bitmap failed: {err}"),
    };
    assert_eq!(renderer.bitmap_count(), 1);
    assert!(renderer.destroy_bitmap(bmp_id).is_ok());
    assert_eq!(renderer.bitmap_count(), 0);
    assert!(matches!(
        renderer.destroy_bitmap(bmp_id),
        Err(UiError::BitmapNotFound(_))
    ));

    renderer.simulate_device_loss();
    assert_eq!(renderer.bitmap_epoch(), 1);
}

#[test]
fn noop_renderer_rejects_invalid_bitmap_uploads() {
    let mut renderer = NoopRenderer::default();
    let pixels = vec![255u8; 4 * 4 * 4];
    let bad_cases = [
        BitmapUpload {
            width: 0,
            height: 4,
            stride: 16,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels,
        },
        BitmapUpload {
            width: 4,
            height: 0,
            stride: 16,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels,
        },
        BitmapUpload {
            width: 4,
            height: 4,
            stride: 16,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: f32::NAN,
            pixels: &pixels,
        },
        BitmapUpload {
            width: 4,
            height: 4,
            stride: 12,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels,
        },
        BitmapUpload {
            width: 4,
            height: 4,
            stride: 16,
            format: BitmapPixelFormat::Bgra8Premul,
            dpi: 96.0,
            pixels: &pixels[..16],
        },
    ];
    for case in bad_cases {
        assert!(matches!(
            renderer.upload_bitmap(case),
            Err(UiError::InvalidMetric(_))
        ));
    }
}

#[test]
fn draw_bitmap_scene_validation_rejects_bad_opacity() {
    let mut bad_scene = FrameScene::with_capacity(100.0, 100.0, LayoutDirection::Ltr, 1);
    bad_scene.push(DrawOp::DrawBitmap {
        bitmap: BitmapId(1),
        dest: Rect::new(0.0, 0.0, 32.0, 32.0),
        opacity: 1.5,
    });
    assert!(matches!(
        bad_scene.validate(),
        Err(UiError::InvalidMetric(_))
    ));
}

#[test]
fn noop_renderer_deferred_frame_and_commit_batch_succeed() {
    let mut renderer = NoopRenderer::default();
    let id = match renderer.create_surface(NativeSurfaceHandle(1), SurfaceConfig::default()) {
        Ok(id) => id,
        Err(err) => panic!("create_surface failed: {err}"),
    };
    let mut scene = FrameScene::with_capacity(420.0, 320.0, LayoutDirection::Ltr, 1);
    scene.dirty_rect = Some(Rect::new(0.0, 0.0, 50.0, 40.0));
    let stats = match renderer.render_frame_deferred(id, &scene) {
        Ok(s) => s,
        Err(err) => panic!("render_frame_deferred failed: {err}"),
    };
    assert_eq!(stats.dirty_area_px, 2_000);
    assert!(renderer.commit_batch().is_ok());
}
