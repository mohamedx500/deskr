//! Reusable modern Windows 11 section frames, gallery cards, nav glyphs, and scrollbars for `--center`.

use deskr_ui_kit::{Color, DrawOp, Point, Rect, mirror_rect};

use crate::scene::UiCtx;
use crate::state::{CenterAction, CenterNavTab};
pub(crate) use crate::ui_glyphs::draw_cursor_vector_fallback;

/// Specification for one preview-before-apply gallery card.
pub(crate) struct GalleryCardSpec<'a> {
    pub(crate) thumb_h: f32,
    pub(crate) meta_text: &'a str,
    pub(crate) button_label: &'a str,
    pub(crate) is_previewed: bool,
    pub(crate) is_active: bool,
    pub(crate) action: CenterAction,
}

/// Computes total height of a [`GalleryCardSpec`] so `FlowRow` never clips or overlaps at `2.25x` scale.
pub(crate) fn gallery_card_height(ctx: &UiCtx<'_>, thumb_h: f32) -> f32 {
    thumb_h + 26.0 + ctx.line_h(20.0) + ctx.row_h(30.0)
}

/// Renders a gallery card with custom thumbnail area, single-layer `card_bg` metadata, and select button.
pub(crate) fn draw_gallery_card<F>(
    ctx: &mut UiCtx<'_>,
    logical: Rect,
    spec: GalleryCardSpec<'_>,
    draw_thumb: F,
) where
    F: FnOnce(&mut UiCtx<'_>, Rect),
{
    let meta_h = ctx.line_h(20.0);
    let btn_h = ctx.row_h(30.0);
    let upper_h = spec.thumb_h + 16.0 + meta_h;
    let upper = mirror_rect(
        ctx.container_w,
        Rect::new(
            logical.x + 1.0,
            logical.y + 1.0,
            logical.width - 2.0,
            upper_h,
        ),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: upper,
        radius: ctx.tokens.radii.md,
        color: ctx.tokens.card_bg,
    });
    let thumb_logical = Rect::new(
        logical.x + 8.0,
        logical.y + 8.0,
        (logical.width - 16.0).max(24.0),
        spec.thumb_h,
    );
    draw_thumb(ctx, thumb_logical);
    if spec.is_active {
        draw_active_check_badge(ctx, thumb_logical);
    }
    draw_gallery_card_footer(ctx, logical, &spec, meta_h, upper_h, btn_h);
}

fn draw_gallery_card_footer(
    ctx: &mut UiCtx<'_>,
    logical: Rect,
    spec: &GalleryCardSpec<'_>,
    meta_h: f32,
    upper_h: f32,
    btn_h: f32,
) {
    ctx.push_text(
        Rect::new(
            logical.x + 8.0,
            logical.y + spec.thumb_h + 12.0,
            (logical.width - 16.0).max(24.0),
            meta_h,
        ),
        spec.meta_text,
        11.0,
        false,
        ctx.tokens.text_secondary,
    );
    ctx.push_button(
        Rect::new(
            logical.x + 6.0,
            logical.y + upper_h + 4.0,
            (logical.width - 12.0).max(24.0),
            btn_h,
        ),
        spec.button_label,
        spec.is_previewed || spec.is_active,
        spec.action.clone(),
    );
    let outer = mirror_rect(ctx.container_w, logical, ctx.dir);
    let highlighted = spec.is_previewed || spec.is_active;
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: outer,
        radius: ctx.tokens.radii.md,
        stroke_width: if spec.is_previewed {
            2.0
        } else if spec.is_active {
            1.5
        } else {
            1.0
        },
        color: if highlighted {
            ctx.tokens.accent
        } else {
            ctx.tokens.border_subtle
        },
    });
}

fn draw_active_check_badge(ctx: &mut UiCtx<'_>, thumb_logical: Rect) {
    let badge = mirror_rect(
        ctx.container_w,
        Rect::new(
            thumb_logical.right() - 20.0,
            thumb_logical.y + 4.0,
            16.0,
            16.0,
        ),
        ctx.dir,
    );
    let c = Point::new(badge.x + 8.0, badge.y + 8.0);
    ctx.scene.push(DrawOp::StrokeCircle {
        center: c,
        radius: 7.0,
        stroke_width: 2.0,
        color: ctx.tokens.accent,
    });
    ctx.scene.push(DrawOp::DrawLine {
        p0: Point::new(c.x - 3.5, c.y + 0.2),
        p1: Point::new(c.x - 1.0, c.y + 2.8),
        stroke_width: 1.8,
        color: ctx.tokens.accent,
    });
    ctx.scene.push(DrawOp::DrawLine {
        p0: Point::new(c.x - 1.0, c.y + 2.8),
        p1: Point::new(c.x + 3.8, c.y - 2.5),
        stroke_width: 1.8,
        color: ctx.tokens.accent,
    });
}

/// Draws a subtle rounded border section frame with a leading accent marker bar.
pub(crate) fn draw_section_frame(ctx: &mut UiCtx<'_>, logical: Rect) {
    let frame = mirror_rect(ctx.container_w, logical, ctx.dir);
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: frame,
        radius: ctx.tokens.radii.lg,
        stroke_width: 1.0,
        color: ctx.tokens.border_subtle,
    });
    let bar = mirror_rect(
        ctx.container_w,
        Rect::new(logical.x + 4.0, logical.y + 10.0, 2.0, 16.0),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::DrawLine {
        p0: Point::new(bar.x + 1.0, bar.y),
        p1: Point::new(bar.x + 1.0, bar.bottom()),
        stroke_width: 2.5,
        color: ctx.tokens.accent,
    });
}

/// Draws the active vertical accent pill and geometric icon inside a left-rail navigation button.
pub(crate) fn draw_nav_affordance(
    ctx: &mut UiCtx<'_>,
    tab: CenterNavTab,
    btn_logical: Rect,
    selected: bool,
) {
    let cy = btn_logical.y + btn_logical.height * 0.5;
    if selected {
        let bar = mirror_rect(
            ctx.container_w,
            Rect::new(btn_logical.x + 4.0, cy - 8.0, 3.0, 16.0),
            ctx.dir,
        );
        ctx.scene.push(DrawOp::DrawLine {
            p0: Point::new(bar.x + 1.5, bar.y),
            p1: Point::new(bar.x + 1.5, bar.bottom()),
            stroke_width: 3.0,
            color: ctx.tokens.accent,
        });
    }
    let icon_box = mirror_rect(
        ctx.container_w,
        Rect::new(btn_logical.x + 12.0, cy - 6.0, 12.0, 12.0),
        ctx.dir,
    );
    let fg = if selected {
        ctx.tokens.accent
    } else {
        ctx.tokens.text_secondary
    };
    draw_nav_glyph(ctx, tab, icon_box, fg);
}

fn draw_nav_glyph(ctx: &mut UiCtx<'_>, tab: CenterNavTab, r: Rect, fg: Color) {
    match tab {
        CenterNavTab::Boxes | CenterNavTab::Wallpapers | CenterNavTab::Themes => {
            draw_nav_glyph_primary(ctx, tab, r, fg);
        }
        _ => draw_nav_glyph_secondary(ctx, tab, r, fg),
    }
}

fn draw_nav_glyph_primary(ctx: &mut UiCtx<'_>, tab: CenterNavTab, r: Rect, fg: Color) {
    let (cx, cy) = (r.x + 6.0, r.y + 6.0);
    match tab {
        CenterNavTab::Boxes => {
            for (dx, dy) in [(0.0, 0.0), (6.5, 0.0), (0.0, 6.5), (6.5, 6.5)] {
                ctx.scene.push(DrawOp::StrokeRoundedRect {
                    rect: Rect::new(r.x + dx, r.y + dy, 4.8, 4.8),
                    radius: 1.0,
                    stroke_width: 1.3,
                    color: fg,
                });
            }
        }
        CenterNavTab::Wallpapers => {
            ctx.scene.push(DrawOp::StrokeRoundedRect {
                rect: r,
                radius: 2.0,
                stroke_width: 1.3,
                color: fg,
            });
            for (p0, p1) in [
                (Point::new(r.x + 2.0, r.bottom() - 2.5), Point::new(cx, cy)),
                (
                    Point::new(cx, cy),
                    Point::new(r.right() - 2.0, r.bottom() - 2.5),
                ),
            ] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0,
                    p1,
                    stroke_width: 1.3,
                    color: fg,
                });
            }
        }
        _ => {
            ctx.scene.push(DrawOp::StrokeCircle {
                center: Point::new(cx, cy),
                radius: 5.5,
                stroke_width: 1.4,
                color: fg,
            });
            ctx.scene.push(DrawOp::StrokeCircle {
                center: Point::new(cx + 1.8, cy - 1.8),
                radius: 1.4,
                stroke_width: 1.3,
                color: fg,
            });
        }
    }
}

fn draw_nav_glyph_secondary(ctx: &mut UiCtx<'_>, tab: CenterNavTab, r: Rect, fg: Color) {
    let (cx, cy) = (r.x + 6.0, r.y + 6.0);
    match tab {
        CenterNavTab::Widgets => {
            ctx.scene.push(DrawOp::StrokeCircle {
                center: Point::new(cx, cy),
                radius: 5.5,
                stroke_width: 1.4,
                color: fg,
            });
            for end in [Point::new(cx, cy - 3.5), Point::new(cx + 2.8, cy)] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0: Point::new(cx, cy),
                    p1: end,
                    stroke_width: 1.4,
                    color: fg,
                });
            }
        }
        CenterNavTab::Cursors => {
            let tip = Point::new(r.x + 2.5, r.y + 1.5);
            let btm = Point::new(r.x + 2.5, r.bottom() - 1.5);
            let rgt = Point::new(r.right() - 2.0, cy + 1.5);
            for (p0, p1) in [(tip, btm), (btm, rgt), (rgt, tip)] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0,
                    p1,
                    stroke_width: 1.4,
                    color: fg,
                });
            }
        }
        _ => {
            for (dy, kx) in [(3.5f32, 4.2f32), (8.5, 8.0)] {
                ctx.scene.push(DrawOp::DrawLine {
                    p0: Point::new(r.x + 1.0, r.y + dy),
                    p1: Point::new(r.right() - 1.0, r.y + dy),
                    stroke_width: 1.3,
                    color: fg,
                });
                ctx.scene.push(DrawOp::StrokeCircle {
                    center: Point::new(r.x + kx, r.y + dy),
                    radius: 1.8,
                    stroke_width: 1.3,
                    color: fg,
                });
            }
        }
    }
}

/// Draws a right-edge (LTR) or left-edge (RTL) proportional scrollbar indicator when body overflows.
pub(crate) fn draw_center_scrollbar(ctx: &mut UiCtx<'_>, scroll_y: f32, viewport_h: f32) {
    let max_bottom = ctx
        .hits
        .iter()
        .filter(|h| !matches!(h.action, CenterAction::SelectNav(_)))
        .map(|h| h.rect.bottom() + scroll_y)
        .fold(0.0_f32, f32::max);
    let max_scroll = (max_bottom - (viewport_h - 24.0)).max(0.0);
    if max_scroll <= 1.0 {
        return;
    }
    let track_h = (viewport_h - 32.0).max(40.0);
    let track = mirror_rect(
        ctx.container_w,
        Rect::new(ctx.container_w - 10.0, 16.0, 5.0, track_h),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: track,
        radius: 2.5,
        color: ctx.tokens.scrollbar_track,
    });
    let ratio = (viewport_h / (viewport_h + max_scroll)).clamp(0.12, 1.0);
    let thumb_h = (track_h * ratio).max(24.0);
    let thumb_y = track.y + (track_h - thumb_h) * (scroll_y / max_scroll).clamp(0.0, 1.0);
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(track.x, thumb_y, track.width, thumb_h),
        radius: 2.5,
        color: ctx.tokens.scrollbar_thumb,
    });
}
