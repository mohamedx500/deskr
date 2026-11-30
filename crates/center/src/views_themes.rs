//! `Themes` view inside Control Center (miniature desktop preview, OSS theme gallery, shell tweaks).

use std::path::PathBuf;

use deskr_core::{CursorRole, ThemeManifest, ThemeMode};
use deskr_features::asset_library::resolve_theme_wallpaper_path;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::{
    GalleryCardSpec, draw_cursor_vector_fallback, draw_gallery_card, gallery_card_height,
};
use crate::views_themes_opts::draw_personalization_controls;

pub(crate) fn build_themes_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(26.0)),
        &cat.center.themes_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(32.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(22.0)), banner);
        y += ctx.line_h(26.0);
    }
    y = draw_live_theme_preview(state, cat, body, y, ctx);
    y = draw_theme_gallery(state, cat, body, y, ctx);
    draw_personalization_controls(state, cat, body, y, ctx);
}

fn find_manifest<'a>(state: &'a CenterState, id: &str) -> Option<&'a ThemeManifest> {
    state.available_theme_manifests.iter().find(|m| m.id == id)
}

fn rgb_color(rgb: u32, alpha: u8) -> Color {
    Color::rgba(
        ((rgb >> 16) & 0xFF) as u8,
        ((rgb >> 8) & 0xFF) as u8,
        (rgb & 0xFF) as u8,
        alpha,
    )
}

fn draw_live_theme_preview(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let preview_id = state.effective_preview_theme_id();
    let is_active = state.config.themes.active_theme_id.as_deref() == Some(preview_id);
    let l1_h = ctx.line_h(24.0);
    let l2_h = ctx.line_h(20.0);
    let stage_h = (24.0 + l1_h + l2_h * 2.0 + 14.0).max(118.0);
    let card = mirror_rect(
        ctx.container_w,
        Rect::new(body.x, y, body.width, stage_h),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: card,
        radius: ctx.tokens.radii.lg,
        color: ctx.tokens.card_bg,
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: card,
        radius: ctx.tokens.radii.lg,
        stroke_width: if is_active { 1.2 } else { 1.8 },
        color: if is_active {
            ctx.tokens.border_subtle
        } else {
            ctx.tokens.accent
        },
    });

    if let Some(m) = find_manifest(state, preview_id) {
        draw_mini_desktop_composition(
            state,
            m,
            Rect::new(body.x + 12.0, y + 12.0, 168.0, 94.0),
            true,
            ctx,
        );
        draw_theme_stage_text(m, is_active, cat, body, y, l1_h, l2_h, ctx);
    }
    draw_theme_stage_actions(is_active, cat, body, y + stage_h + 10.0, ctx)
}

fn draw_theme_stage_actions(
    is_active: bool,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut row = FlowRow::new(body.x, y, body.right(), ctx.row_h(34.0), 8.0, 8.0);
    ctx.push_button(
        row.next_rect(172.0),
        &cat.center.th_apply_selected,
        !is_active,
        CenterAction::ApplyPreviewedTheme,
    );
    ctx.push_button(
        row.next_rect(164.0),
        &cat.center.th_revert,
        false,
        CenterAction::RevertTheme,
    );
    ctx.push_button(
        row.next_rect(168.0),
        &cat.center.th_import,
        false,
        CenterAction::ImportThemeBundle,
    );
    ctx.push_button(
        row.next_rect(168.0),
        &cat.center.th_export,
        false,
        CenterAction::ExportThemeBundle,
    );
    row.finish_y(14.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_theme_stage_text(
    m: &ThemeManifest,
    is_active: bool,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    l1_h: f32,
    l2_h: f32,
    ctx: &mut UiCtx<'_>,
) {
    let tx = body.x + 192.0;
    let tw = (body.width - 204.0).max(80.0);
    ctx.push_text(
        Rect::new(tx, y + 12.0, tw, l1_h),
        &m.name,
        14.5,
        true,
        ctx.tokens.text_primary,
    );
    let mode_lbl = match m.theme_mode {
        ThemeMode::Light => &cat.center.theme_light,
        ThemeMode::HighContrast => &cat.center.theme_hc,
        _ => &cat.center.theme_dark,
    };
    ctx.push_text(
        Rect::new(tx, y + 16.0 + l1_h, tw, l2_h),
        &format!("{mode_lbl} | {}", m.cursor_pack_id),
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    let badge = if is_active {
        &cat.center.active_badge
    } else {
        &cat.center.previewing_badge
    };
    ctx.push_text(
        Rect::new(tx, y + 20.0 + l1_h + l2_h, tw, l2_h),
        &format!("{} | {badge}", m.license),
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
}

fn draw_mini_desktop_composition(
    state: &CenterState,
    m: &ThemeManifest,
    logical: Rect,
    is_hero: bool,
    ctx: &mut UiCtx<'_>,
) {
    let themes_dir = state
        .diagnostics
        .as_ref()
        .map(|d| PathBuf::from(&d.data_dir).join("themes"));
    let desk = mirror_rect(ctx.container_w, logical, ctx.dir);
    let (cw, ch) = if is_hero { (280, 160) } else { (160, 96) };
    let bmp_id = resolve_theme_wallpaper_path(m, themes_dir.as_deref())
        .and_then(|p| state.image_thumb(&p, cw, ch));
    if let Some(bmp) = bmp_id {
        ctx.scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest: desk,
            opacity: 1.0,
        });
    } else {
        ctx.scene.push(DrawOp::FillRoundedRect {
            rect: desk,
            radius: ctx.tokens.radii.sm,
            color: rgb_color(m.wallpaper_bg_rgb, 255),
        });
    }
    draw_mini_box_and_taskbar(state, m, logical, is_hero, ctx);
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: desk,
        radius: ctx.tokens.radii.sm,
        stroke_width: 1.0,
        color: rgb_color(m.accent_rgb, 220),
    });
}

fn draw_mini_box_and_taskbar(
    state: &CenterState,
    m: &ThemeManifest,
    logical: Rect,
    is_hero: bool,
    ctx: &mut UiCtx<'_>,
) {
    let accent = rgb_color(m.accent_rgb, 255);
    let box_rgb = m
        .box_appearance
        .color_rgb
        .unwrap_or(if m.theme_mode == ThemeMode::Light {
            0xF8FAFC
        } else {
            0x1E293B
        });
    let mini_box = mirror_rect(
        ctx.container_w,
        Rect::new(
            logical.x + 10.0,
            logical.y + 10.0,
            logical.width * 0.48,
            logical.height * 0.54,
        ),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: mini_box,
        radius: 4.0,
        color: rgb_color(box_rgb, 225),
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: mini_box,
        radius: 4.0,
        stroke_width: 1.0,
        color: accent,
    });
    ctx.scene.push(DrawOp::DrawLine {
        p0: Point::new(mini_box.x + 6.0, mini_box.y + 8.0),
        p1: Point::new(mini_box.right() - 6.0, mini_box.y + 8.0),
        stroke_width: 2.0,
        color: accent,
    });
    draw_mini_cursor_and_taskbar(state, m, logical, is_hero, box_rgb, accent, ctx);
}

fn draw_mini_cursor_and_taskbar(
    state: &CenterState,
    m: &ThemeManifest,
    logical: Rect,
    is_hero: bool,
    box_rgb: u32,
    accent: Color,
    ctx: &mut UiCtx<'_>,
) {
    let cur_sz = if is_hero { 26.0 } else { 22.0 };
    let cur_cache = if is_hero { 48 } else { 32 };
    let cur_dest = mirror_rect(
        ctx.container_w,
        Rect::new(
            logical.right() - cur_sz - 14.0,
            logical.y + 16.0,
            cur_sz,
            cur_sz,
        ),
        ctx.dir,
    );
    if let Some(cbmp) = state.cursor_thumb(&m.cursor_pack_id, CursorRole::Arrow, cur_cache) {
        ctx.scene.push(DrawOp::DrawBitmap {
            bitmap: cbmp,
            dest: cur_dest,
            opacity: 1.0,
        });
    } else {
        draw_cursor_vector_fallback(
            ctx,
            cur_dest,
            CursorRole::Arrow,
            Color::rgb(248, 250, 252),
            accent,
        );
    }

    let tb = mirror_rect(
        ctx.container_w,
        Rect::new(
            logical.x + 4.0,
            logical.bottom() - 10.0,
            logical.width - 8.0,
            6.0,
        ),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: tb,
        radius: 3.0,
        color: rgb_color(box_rgb, 215),
    });
}

fn draw_theme_gallery(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.center.th_gallery_heading,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(28.0);

    let thumb_h = 72.0;
    let card_h = gallery_card_height(ctx, thumb_h);
    let mut grid = FlowRow::new(body.x, y, body.right(), card_h, 10.0, 10.0);
    let preview_id = state.effective_preview_theme_id();
    let active_id = state.config.themes.active_theme_id.as_deref();

    for m in &state.available_theme_manifests {
        let is_active = active_id == Some(m.id.as_str());
        let is_previewed = preview_id == m.id;
        let meta = if is_active {
            format!("{} | {}", m.cursor_pack_id, cat.center.active_badge)
        } else {
            m.cursor_pack_id.clone()
        };
        let m_clone = m.clone();
        draw_gallery_card(
            ctx,
            grid.next_rect(194.0),
            GalleryCardSpec {
                thumb_h,
                meta_text: &meta,
                button_label: &m.name,
                is_previewed,
                is_active,
                action: CenterAction::PreviewTheme(m.id.clone()),
            },
            |c, tr| draw_mini_desktop_composition(state, &m_clone, tr, false, c),
        );
    }
    grid.finish_y(16.0)
}
