//! Direct2D `ID2D1PathGeometry` Lamé super-ellipse (Apple squircle, Samsung One UI, Circle) renderer.

use deskr_ui_kit::{Color, Rect};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1Factory, ID2D1PathGeometry, ID2D1SolidColorBrush,
};
use windows_numerics::Vector2;

const SEGMENTS: usize = 64;

pub(crate) fn draw_superellipse_op(
    dc: &ID2D1DeviceContext,
    brush: &ID2D1SolidColorBrush,
    rect: Rect,
    exponent: f32,
    stroke_width: Option<f32>,
    color: Color,
) {
    if rect.width <= 0.5 || rect.height <= 0.5 {
        return;
    }
    let Some(geom) = build_superellipse_geometry(dc, rect, exponent) else {
        return;
    };
    let [r, g, b, a] = color.to_f32_rgba();
    let d2d_color = D2D1_COLOR_F { r, g, b, a };
    // SAFETY: `dc`, `brush`, and `geom` are valid inside an active Direct2D draw session.
    unsafe {
        brush.SetColor(&d2d_color);
        match stroke_width {
            Some(w) => dc.DrawGeometry(&geom, brush, w, None),
            None => dc.FillGeometry(&geom, brush, None),
        }
    }
}

fn build_superellipse_geometry(
    dc: &ID2D1DeviceContext,
    rect: Rect,
    exponent: f32,
) -> Option<ID2D1PathGeometry> {
    // SAFETY: `dc` is a valid `ID2D1DeviceContext`; `GetFactory` returns its owning factory.
    let factory: ID2D1Factory = unsafe { dc.GetFactory() }.ok()?;
    // SAFETY: `factory` is valid; creates a standalone path geometry.
    let geom = unsafe { factory.CreatePathGeometry() }.ok()?;
    // SAFETY: Opens the geometry sink on the freshly created `ID2D1PathGeometry`.
    let sink = unsafe { geom.Open() }.ok()?;

    let n = exponent.clamp(2.0, 8.0);
    let inv_p = 2.0 / n;
    let cx = rect.x + rect.width * 0.5;
    let cy = rect.y + rect.height * 0.5;
    let rx = rect.width * 0.5;
    let ry = rect.height * 0.5;
    let mut pts = [Vector2::default(); SEGMENTS];
    for (i, pt) in pts.iter_mut().enumerate() {
        let theta = (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
        let (s, c) = theta.sin_cos();
        let x = cx + rx * c.signum() * c.abs().powf(inv_p);
        let y = cy + ry * s.signum() * s.abs().powf(inv_p);
        *pt = Vector2 { X: x, Y: y };
    }
    // SAFETY: `sink` is open; `BeginFigure`, `AddLines`, `EndFigure`, and `Close` are balanced.
    unsafe {
        sink.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLines(&pts[1..]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close().ok()?;
    }
    Some(geom)
}
