//! Pure-Rust vector SVG cursor document model and 4x-supersampled rasterizer (`M2.3`).

use crate::config_reload::val_err;
use crate::cursor_format::{CursorBitmapFrame, encode_cur_frames};
use crate::cursor_svg_parse::{parse_single_svg_tag, split_xml_tags};
use crate::error::CoreError;

/// Maximum untrusted SVG cursor document size (`128 KiB`).
pub const MAX_SVG_CURSOR_BYTES: usize = 128 * 1024;

#[derive(Debug, Clone)]
pub(crate) enum VectorShape {
    Polygon {
        pts: Vec<(f32, f32)>,
        fill: Option<[u8; 4]>,
        stroke: Option<([u8; 4], f32)>,
    },
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        fill: Option<[u8; 4]>,
        stroke: Option<([u8; 4], f32)>,
    },
}

/// Parsed vector cursor document ready for multi-DPI rasterization.
#[derive(Debug, Clone)]
pub struct ParsedSvgCursor {
    view_w: f32,
    view_h: f32,
    hotspot_norm: Option<(f32, f32)>,
    shapes: Vec<VectorShape>,
}

/// Parses a bounded vector cursor SVG document (`<svg>`, `<polygon>`, `<rect>`, `<circle>`, `<path>`).
pub fn parse_svg_cursor(raw: &str) -> Result<ParsedSvgCursor, CoreError> {
    if raw.len() > MAX_SVG_CURSOR_BYTES {
        return Err(val_err("svg_cursor", "SVG exceeds 128 KiB limit"));
    }
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
    let mut view_w = 32.0_f32;
    let mut view_h = 32.0_f32;
    let mut hotspot_norm = None;
    let mut shapes = Vec::new();

    for tag in split_xml_tags(clean) {
        if shapes.len() >= 128 {
            break;
        }
        parse_single_svg_tag(
            tag,
            &mut view_w,
            &mut view_h,
            &mut hotspot_norm,
            &mut shapes,
        );
    }
    if shapes.is_empty() || !(4.0..=1024.0).contains(&view_w) || !(4.0..=1024.0).contains(&view_h) {
        return Err(val_err("svg_cursor", "no drawable vector shapes found"));
    }
    Ok(ParsedSvgCursor {
        view_w,
        view_h,
        hotspot_norm,
        shapes,
    })
}

/// Panic-free fuzz entrypoint for vector cursor SVG parsing and rasterization.
pub fn fuzz_parse_svg_cursor(raw: &[u8]) {
    if raw.len() <= MAX_SVG_CURSOR_BYTES
        && let Ok(text) = std::str::from_utf8(raw)
        && let Ok(doc) = parse_svg_cursor(text)
    {
        let _ = rasterize_svg_to_cur(&doc, &[32], (0.0, 0.0));
    }
}

/// Rasterizes `doc` at each pixel size in `sizes_px` (`16..=256`) and encodes a multi-DPI `.cur`.
pub fn rasterize_svg_to_cur(
    doc: &ParsedSvgCursor,
    sizes_px: &[u16],
    fallback_hotspot_norm: (f32, f32),
) -> Result<Vec<u8>, CoreError> {
    let (hnx, hny) = doc.hotspot_norm.unwrap_or(fallback_hotspot_norm);
    let mut frames = Vec::with_capacity(sizes_px.len());
    for &sz in sizes_px {
        let edge = sz.clamp(16, 256);
        let bgra = rasterize_frame_4x(doc, edge);
        let hx = ((f32::from(edge) * hnx.clamp(0.0, 1.0)).round() as u16).min(edge - 1);
        let hy = ((f32::from(edge) * hny.clamp(0.0, 1.0)).round() as u16).min(edge - 1);
        frames.push(CursorBitmapFrame {
            width: edge,
            height: edge,
            hotspot_x: hx,
            hotspot_y: hy,
            bgra,
        });
    }
    encode_cur_frames(&frames)
}

fn rasterize_frame_4x(doc: &ParsedSvgCursor, edge: u16) -> Vec<u8> {
    let e = usize::from(edge);
    let sx = doc.view_w / (edge as f32);
    let sy = doc.view_h / (edge as f32);
    let mut out = vec![0u8; e * e * 4];
    let offsets = [0.125_f32, 0.375, 0.625, 0.875];

    for py in 0..e {
        for px in 0..e {
            let mut sum = [0.0_f32; 4];
            for &oy in &offsets {
                for &ox in &offsets {
                    let vx = ((px as f32) + ox) * sx;
                    let vy = ((py as f32) + oy) * sy;
                    let sample = sample_shapes_at(&doc.shapes, vx, vy);
                    let a = sample[3];
                    sum[0] += sample[0] * a;
                    sum[1] += sample[1] * a;
                    sum[2] += sample[2] * a;
                    sum[3] += a;
                }
            }
            let out_a = (sum[3] / 16.0).clamp(0.0, 1.0);
            if out_a > 1.0 / 512.0 {
                let idx = (py * e + px) * 4;
                let inv = 1.0 / sum[3];
                out[idx] = (sum[2] * inv * 255.0).round() as u8;
                out[idx + 1] = (sum[1] * inv * 255.0).round() as u8;
                out[idx + 2] = (sum[0] * inv * 255.0).round() as u8;
                out[idx + 3] = ((out_a * 255.0).round() as u8).max(1);
            }
        }
    }
    out
}

fn sample_shapes_at(shapes: &[VectorShape], x: f32, y: f32) -> [f32; 4] {
    let mut dst = [0.0_f32; 4];
    for shape in shapes {
        match shape {
            VectorShape::Polygon { pts, fill, stroke } => {
                if let Some(c) = fill
                    && point_in_polygon(pts, x, y)
                {
                    blend_over(&mut dst, *c);
                }
                if let Some((sc, sw)) = stroke
                    && dist_sq_to_poly_edges(pts, x, y) <= (sw * 0.5) * (sw * 0.5)
                {
                    blend_over(&mut dst, *sc);
                }
            }
            VectorShape::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
            } => {
                let d = ((x - cx) * (x - cx) + (y - cy) * (y - cy)).sqrt();
                if let Some(c) = fill
                    && d <= *r
                {
                    blend_over(&mut dst, *c);
                }
                if let Some((sc, sw)) = stroke
                    && (d - *r).abs() <= sw * 0.5
                {
                    blend_over(&mut dst, *sc);
                }
            }
        }
    }
    dst
}

fn blend_over(dst: &mut [f32; 4], src_rgba: [u8; 4]) {
    let sa = f32::from(src_rgba[3]) / 255.0;
    let sr = f32::from(src_rgba[0]) / 255.0;
    let sg = f32::from(src_rgba[1]) / 255.0;
    let sb = f32::from(src_rgba[2]) / 255.0;
    let da = dst[3];
    let out_a = sa + da * (1.0 - sa);
    if out_a > 0.0 {
        dst[0] = (sr * sa + dst[0] * da * (1.0 - sa)) / out_a;
        dst[1] = (sg * sa + dst[1] * da * (1.0 - sa)) / out_a;
        dst[2] = (sb * sa + dst[2] * da * (1.0 - sa)) / out_a;
        dst[3] = out_a;
    }
}

fn point_in_polygon(pts: &[(f32, f32)], x: f32, y: f32) -> bool {
    if pts.len() < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn dist_sq_to_poly_edges(pts: &[(f32, f32)], x: f32, y: f32) -> f32 {
    if pts.len() < 2 {
        return f32::INFINITY;
    }
    let mut best = f32::INFINITY;
    for i in 0..pts.len() {
        let (ax, ay) = pts[i];
        let (bx, by) = pts[(i + 1) % pts.len()];
        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq > 1e-6 {
            (((x - ax) * dx + (y - ay) * dy) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let px = ax + t * dx;
        let py = ay + t * dy;
        best = best.min((x - px) * (x - px) + (y - py) * (y - py));
    }
    best
}
