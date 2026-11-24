#![forbid(unsafe_code)]
//! Verifies `TextRequest::single_line` clips and trims long text within `bounds` on D2D surfaces.

#[cfg(windows)]
mod windows_tests {
    use deskr_platform::{DesktopHost, SurfacePresentationMode};
    use deskr_platform_windows::WindowsDesktopHost;
    use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
    use deskr_platform_windows::desktop_surface::capture_window_pixel_rgba;
    use deskr_platform_windows::desktop_window::{
        DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
    };
    use deskr_render_d2d::D2dRenderer;
    use deskr_ui_kit::{
        Color, DrawOp, FrameScene, LayoutDirection, NativeSurfaceHandle, Rect, RendererBackend,
        SurfaceConfig, TextRequest, TextStyle,
    };

    fn render_and_count_lit_pixels(
        hwnd: isize,
        width: u32,
        height: u32,
        bounds: Rect,
    ) -> (usize, usize) {
        let mut renderer = match D2dRenderer::new_warp() {
            Ok(r) => r,
            Err(err) => panic!("D2dRenderer::new_warp failed: {err}"),
        };
        let cfg = SurfaceConfig {
            width,
            height,
            dpi: 96.0,
            premultiplied_alpha: true,
        };
        let surf_id = match renderer.create_surface(NativeSurfaceHandle(hwnd), cfg) {
            Ok(id) => id,
            Err(err) => panic!("create_surface failed: {err}"),
        };
        let mut scene =
            FrameScene::with_capacity(width as f32, height as f32, LayoutDirection::Ltr, 2);
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(0.0, 0.0, width as f32, height as f32),
            radius: 0.0,
            color: Color::rgb(0, 0, 0),
        });
        scene.push(DrawOp::DrawText {
            request: TextRequest {
                text: "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM".to_owned(),
                bounds,
                style: TextStyle {
                    font_size: 16.0,
                    color: Color::rgb(255, 255, 255),
                    ..TextStyle::default()
                },
                single_line: true,
            },
        });
        assert!(renderer.render_frame(surf_id, &scene).is_ok());
        pump_pending_messages();

        let inside_lit = count_lit(hwnd, 12..88, 20..48, 2);
        let outside_lit = count_lit(hwnd, 94..260, 18..52, 2);
        assert!(renderer.destroy_surface(surf_id).is_ok());
        (inside_lit, outside_lit)
    }

    fn count_lit(
        hwnd: isize,
        xs: std::ops::Range<i32>,
        ys: std::ops::Range<i32>,
        step: usize,
    ) -> usize {
        let mut lit = 0usize;
        for y in ys.step_by(step) {
            for x in xs.clone().step_by(step) {
                if let Ok((r, g, b, _)) = capture_window_pixel_rgba(hwnd, x, y)
                    && (r > 0 || g > 0 || b > 0)
                {
                    lit += 1;
                }
            }
        }
        lit
    }

    #[test]
    fn single_line_text_paints_zero_lit_pixels_outside_bounds_right() {
        let _desk = ensure_default_desktop_on_current_thread().ok();
        let root_hwnd = WindowsDesktopHost
            .detect_desktop_hierarchy()
            .map_or(0, |h| h.desktop_root_hwnd);
        let win_cfg = DesktopWindowConfig {
            title: "deskr_test_single_line_clip".to_owned(),
            x: 40,
            y: 40,
            width: 300,
            height: 80,
            presentation: SurfacePresentationMode::DirectComposition,
            corner_radius_px: 0,
        };
        let win = match DesktopLayerWindow::create(root_hwnd, &win_cfg) {
            Ok(w) => w,
            Err(err) => panic!("DesktopLayerWindow::create failed: {err}"),
        };
        let bounds = Rect::new(10.0, 20.0, 80.0, 30.0);
        let (inside_lit, outside_lit) =
            render_and_count_lit_pixels(win.raw_hwnd(), 300, 80, bounds);
        drop(win);
        pump_pending_messages();

        assert!(
            inside_lit > 0,
            "expected lit glyph pixels inside narrow bounds, got 0"
        );
        assert_eq!(
            outside_lit, 0,
            "single_line text painted {outside_lit} lit pixels outside bounds.right()"
        );
    }
}
