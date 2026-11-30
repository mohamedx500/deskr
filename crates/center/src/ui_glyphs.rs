//! Role-specific vector cursor fallback glyphs for `--center` preview cards.

use deskr_core::CursorRole;
use deskr_ui_kit::{Color, DrawOp, Point, Rect};

use crate::scene::UiCtx;

/// Draws a crisp role-specific vector cursor fallback inside `mirrored_rect` when no bitmap is cached.
pub(crate) fn draw_cursor_vector_fallback(
    ctx: &mut UiCtx<'_>,
    mirrored_rect: Rect,
    role: CursorRole,
    fg: Color,
    accent: Color,
) {
    let cx = mirrored_rect.x + mirrored_rect.width * 0.5;
    let cy = mirrored_rect.y + mirrored_rect.height * 0.5;
    let s = (mirrored_rect.width.min(mirrored_rect.height) / 32.0).clamp(0.55, 1.4);
    match role {
        CursorRole::IBeam | CursorRole::Crosshair | CursorRole::SizeNwse => {
            draw_linear_cursor_fallback(ctx, Point::new(cx, cy), s, role, fg);
        }
        CursorRole::Wait | CursorRole::AppStarting => {
            ctx.scene.push(DrawOp::StrokeCircle {
                center: Point::new(cx, cy),
                radius: 8.5 * s,
                stroke_width: 2.0,
                color: accent,
            });
            ctx.scene.push(DrawOp::StrokeCircle {
                center: Point::new(cx, cy),
                radius: 4.0 * s,
                stroke_width: 1.4,
                color: fg,
            });
        }
        CursorRole::Hand => {
            ctx.scene.push(DrawOp::StrokeRoundedRect {
                rect: Rect::new(cx - 5.5 * s, cy - 3.0 * s, 11.0 * s, 11.0 * s),
                radius: 3.0 * s,
                stroke_width: 1.6,
                color: fg,
            });
            ctx.scene.push(DrawOp::DrawLine {
                p0: Point::new(cx - 2.0 * s, cy - 3.0 * s),
                p1: Point::new(cx - 2.0 * s, cy - 9.5 * s),
                stroke_width: 2.0,
                color: accent,
            });
        }
        _ => {
            let tip = Point::new(cx - 6.0 * s, cy - 9.5 * s);
            let btm = Point::new(cx - 6.0 * s, cy + 9.0 * s);
            let rgt = Point::new(cx + 7.5 * s, cy + 3.0 * s);
            for (p0, p1) in [(tip, btm), (btm, rgt), (rgt, tip)] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0,
                    p1,
                    stroke_width: 1.8,
                    color: fg,
                });
            }
        }
    }
}

fn draw_linear_cursor_fallback(ctx: &mut UiCtx<'_>, c: Point, s: f32, role: CursorRole, fg: Color) {
    match role {
        CursorRole::IBeam => {
            ctx.scene.push(DrawOp::DrawLine {
                p0: Point::new(c.x, c.y - 9.0 * s),
                p1: Point::new(c.x, c.y + 9.0 * s),
                stroke_width: 1.8,
                color: fg,
            });
            for dy in [-9.0 * s, 9.0 * s] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0: Point::new(c.x - 4.0 * s, c.y + dy),
                    p1: Point::new(c.x + 4.0 * s, c.y + dy),
                    stroke_width: 1.6,
                    color: fg,
                });
            }
        }
        CursorRole::Crosshair => {
            for (p0, p1) in [
                (
                    Point::new(c.x - 9.0 * s, c.y),
                    Point::new(c.x + 9.0 * s, c.y),
                ),
                (
                    Point::new(c.x, c.y - 9.0 * s),
                    Point::new(c.x, c.y + 9.0 * s),
                ),
            ] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0,
                    p1,
                    stroke_width: 1.6,
                    color: fg,
                });
            }
        }
        _ => {
            ctx.scene.push(DrawOp::DrawLine {
                p0: Point::new(c.x - 7.5 * s, c.y - 7.5 * s),
                p1: Point::new(c.x + 7.5 * s, c.y + 7.5 * s),
                stroke_width: 1.8,
                color: fg,
            });
        }
    }
}
