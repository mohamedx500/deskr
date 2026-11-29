//! Bounded XML/SVG tag and path attribute parser for `cursor_svg` (`M2.3`).

use crate::cursor_svg::VectorShape;

pub(crate) fn split_xml_tags(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('>') else { break };
        out.push(after[..close].trim());
        rest = &after[close + 1..];
    }
    out
}

pub(crate) fn parse_single_svg_tag(
    tag: &str,
    view_w: &mut f32,
    view_h: &mut f32,
    hotspot: &mut Option<(f32, f32)>,
    shapes: &mut Vec<VectorShape>,
) {
    let tag = tag.trim_end_matches('/').trim();
    if tag.starts_with('?') || tag.starts_with('!') || tag.starts_with('/') {
        return;
    }
    let name = tag.split_whitespace().next().unwrap_or("");
    let fill = parse_color_attr(tag, "fill", Some([255, 255, 255, 255]));
    let stroke_c = parse_color_attr(tag, "stroke", None);
    let sw = attr_f32(tag, "stroke-width")
        .unwrap_or(1.5)
        .clamp(0.5, 16.0);
    let stroke = stroke_c.map(|c| (c, sw));

    if name == "svg" {
        parse_svg_root_attrs(tag, view_w, view_h, hotspot);
        return;
    }
    parse_svg_shape_tag(name, tag, fill, stroke, shapes);
}

fn parse_svg_root_attrs(
    tag: &str,
    view_w: &mut f32,
    view_h: &mut f32,
    hotspot: &mut Option<(f32, f32)>,
) {
    if let Some(vb) = attr_str(tag, "viewBox") {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter_map(|t| t.parse::<f32>().ok())
            .collect();
        if nums.len() == 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            *view_w = nums[2];
            *view_h = nums[3];
        }
    }
    if let (Some(hx), Some(hy)) = (
        attr_f32(tag, "data-hotspot-x"),
        attr_f32(tag, "data-hotspot-y"),
    ) {
        *hotspot = Some((
            (hx / *view_w).clamp(0.0, 1.0),
            (hy / *view_h).clamp(0.0, 1.0),
        ));
    }
}

fn parse_svg_shape_tag(
    name: &str,
    tag: &str,
    fill: Option<[u8; 4]>,
    stroke: Option<([u8; 4], f32)>,
    shapes: &mut Vec<VectorShape>,
) {
    match name {
        "polygon" => {
            if let Some(p_str) = attr_str(tag, "points") {
                let pts = parse_points_list(p_str);
                if pts.len() >= 2 {
                    shapes.push(VectorShape::Polygon { pts, fill, stroke });
                }
            }
        }
        "rect" => {
            let (x, y) = (
                attr_f32(tag, "x").unwrap_or(0.0),
                attr_f32(tag, "y").unwrap_or(0.0),
            );
            let (w, h) = (
                attr_f32(tag, "width").unwrap_or(0.0),
                attr_f32(tag, "height").unwrap_or(0.0),
            );
            if w > 0.0 && h > 0.0 {
                let pts = vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
                shapes.push(VectorShape::Polygon { pts, fill, stroke });
            }
        }
        "circle" => {
            let cx = attr_f32(tag, "cx").unwrap_or(16.0);
            let cy = attr_f32(tag, "cy").unwrap_or(16.0);
            let r = attr_f32(tag, "r").unwrap_or(0.0);
            if r > 0.0 {
                shapes.push(VectorShape::Circle {
                    cx,
                    cy,
                    r,
                    fill,
                    stroke,
                });
            }
        }
        "path" => {
            if let Some(d) = attr_str(tag, "d") {
                let pts = parse_simple_path_points(d);
                if pts.len() >= 2 {
                    shapes.push(VectorShape::Polygon { pts, fill, stroke });
                }
            }
        }
        _ => {}
    }
}

fn attr_str<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    for quote in ['"', '\''] {
        let pat = format!("{key}={quote}");
        if let Some(idx) = tag.find(&pat) {
            let rest = &tag[idx + pat.len()..];
            if let Some(end) = rest.find(quote) {
                return Some(&rest[..end]);
            }
        }
    }
    None
}

fn attr_f32(tag: &str, key: &str) -> Option<f32> {
    attr_str(tag, key)?
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

fn parse_color_attr(tag: &str, key: &str, default: Option<[u8; 4]>) -> Option<[u8; 4]> {
    let Some(raw) = attr_str(tag, key) else {
        return default;
    };
    let s = raw.trim();
    if s.eq_ignore_ascii_case("none") {
        return None;
    }
    let hex = s.strip_prefix('#')?;
    let rgb = match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok()?,
        _ => return None,
    };
    let op = attr_f32(tag, "opacity").unwrap_or(1.0).clamp(0.0, 1.0);
    Some([
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        (op * 255.0).round() as u8,
    ])
}

fn parse_points_list(raw: &str) -> Vec<(f32, f32)> {
    let nums: Vec<f32> = raw
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .take(256)
        .filter_map(|t| t.parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect();
    nums.as_chunks::<2>()
        .0
        .iter()
        .map(|c| (c[0], c[1]))
        .collect()
}

fn parse_simple_path_points(d: &str) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    let mut cur = (0.0_f32, 0.0_f32);
    let mut cmd = 'M';
    let mut nums = Vec::new();
    for tok in d.split(|c: char| c.is_whitespace() || c == ',') {
        if tok.is_empty() || pts.len() >= 128 {
            continue;
        }
        let first = tok.chars().next().unwrap_or(' ');
        if first.is_ascii_alphabetic() {
            flush_path_cmd(cmd, &mut nums, &mut cur, &mut pts);
            cmd = first;
            let rest = &tok[first.len_utf8()..];
            if let Ok(v) = rest.parse::<f32>()
                && v.is_finite()
            {
                nums.push(v);
            }
        } else if let Ok(v) = tok.parse::<f32>()
            && v.is_finite()
        {
            nums.push(v);
        }
    }
    flush_path_cmd(cmd, &mut nums, &mut cur, &mut pts);
    pts
}

fn flush_path_cmd(cmd: char, nums: &mut Vec<f32>, cur: &mut (f32, f32), pts: &mut Vec<(f32, f32)>) {
    match cmd {
        'M' | 'L' => {
            for pair in nums.as_chunks::<2>().0 {
                *cur = (pair[0], pair[1]);
                pts.push(*cur);
            }
        }
        'H' => {
            for &x in nums.iter() {
                cur.0 = x;
                pts.push(*cur);
            }
        }
        'V' => {
            for &y in nums.iter() {
                cur.1 = y;
                pts.push(*cur);
            }
        }
        _ => {}
    }
    nums.clear();
}
