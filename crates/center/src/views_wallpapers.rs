//! `Wallpapers` view inside Control Center (live preview stage, CC0 gallery, modes, fit, auto-pause).

use std::path::Path;

use deskr_core::WallpaperMode;
use deskr_features::asset_library::WallpaperLibraryItem;
use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{Color, DrawOp, Point, Rect, mirror_rect};

use crate::scene::{FlowRow, UiCtx};
use crate::state::{CenterAction, CenterState};
use crate::ui_cards::{GalleryCardSpec, draw_gallery_card, gallery_card_height};
use crate::views_wallpapers_opts::{draw_autopause_toggles, draw_mode_fit_and_schedule};

pub(crate) fn build_wallpapers_view(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let mut y = body.y;
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(26.0)),
        &cat.center.wallpapers_heading,
        17.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(32.0);
    if let Some(ref banner) = state.status_banner {
        ctx.push_status_banner(Rect::new(body.x, y, body.width, ctx.line_h(22.0)), banner);
        y += ctx.line_h(26.0);
    }
    y = draw_wallpaper_preview_stage(state, cat, body, y, ctx);
    y = draw_wallpaper_gallery(state, cat, body, y, ctx);
    y = draw_mode_fit_and_schedule(state, cat, body, y, ctx);
    draw_autopause_toggles(state, cat, body, y, ctx);
}

fn find_wall<'a>(state: &'a CenterState, path_str: &str) -> Option<&'a WallpaperLibraryItem> {
    state
        .available_wallpapers
        .iter()
        .find(|w| w.path.to_string_lossy() == path_str)
}

fn draw_wallpaper_preview_stage(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let preview_str = state.effective_preview_wallpaper_path().unwrap_or_default();
    let item = find_wall(state, &preview_str);
    let is_active = state.config.wallpaper.default_image.as_deref() == Some(preview_str.as_str())
        && state.config.wallpaper.mode != WallpaperMode::Disabled;
    let l1_h = ctx.line_h(24.0);
    let l2_h = ctx.line_h(20.0);
    let stage_h = (24.0 + l1_h + l2_h * 2.0 + 14.0).max(116.0);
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

    let hero_rect = Rect::new(body.x + 12.0, y + 12.0, 160.0, 92.0);
    draw_wallpaper_thumb_box(state, Path::new(&preview_str), 320, 180, hero_rect, ctx);
    if let Some(np) = item.and_then(|w| w.night_pair_path.as_deref()) {
        let inset = Rect::new(
            hero_rect.right() - 58.0,
            hero_rect.bottom() - 36.0,
            54.0,
            32.0,
        );
        draw_wallpaper_thumb_box(state, np, 160, 96, inset, ctx);
    }

    draw_stage_metadata(state, cat, item, &preview_str, is_active, body, y, ctx);
    draw_stage_actions(
        item.and_then(|w| w.night_pair_path.as_ref()).is_some(),
        is_active,
        cat,
        body,
        y + stage_h + 10.0,
        ctx,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_stage_metadata(
    state: &CenterState,
    cat: &LocaleCatalog,
    item: Option<&WallpaperLibraryItem>,
    preview_str: &str,
    is_active: bool,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) {
    let tx = body.x + 184.0;
    let tw = (body.width - 196.0).max(80.0);
    let title = item
        .map(|w| w.title.clone())
        .or_else(|| {
            Path::new(preview_str)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| cat.center.wallpapers_heading.clone());
    let l1_h = ctx.line_h(24.0);
    let l2_h = ctx.line_h(20.0);
    ctx.push_text(
        Rect::new(tx, y + 12.0, tw, l1_h),
        &title,
        14.0,
        true,
        ctx.tokens.text_primary,
    );

    let lic = item.map_or("Local", |w| w.license.as_str());
    let badge = if is_active {
        &cat.center.active_badge
    } else {
        &cat.center.previewing_badge
    };
    ctx.push_text(
        Rect::new(tx, y + 16.0 + l1_h, tw, l2_h),
        &format!("{lic} | {badge}"),
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    let count = state
        .wallpaper_status
        .as_ref()
        .map_or(state.available_wallpapers.len(), |s| {
            s.candidate_count.max(state.available_wallpapers.len())
        });
    ctx.push_text(
        Rect::new(tx, y + 20.0 + l1_h + l2_h, tw, l2_h),
        &format!("{}: {count}", cat.center.wp_candidates),
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
}

fn draw_stage_actions(
    has_night_pair: bool,
    is_active: bool,
    cat: &LocaleCatalog,
    body: Rect,
    y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    let mut row = FlowRow::new(body.x, y, body.right(), ctx.row_h(34.0), 8.0, 8.0);
    ctx.push_button(
        row.next_rect(164.0),
        &cat.center.wp_apply_static,
        !is_active,
        CenterAction::ApplyPreviewedWallpaper,
    );
    if has_night_pair {
        ctx.push_button(
            row.next_rect(204.0),
            &cat.center.wp_apply_day_night,
            false,
            CenterAction::ApplyPreviewedDayNight,
        );
    }
    ctx.push_button(
        row.next_rect(164.0),
        &cat.center.wp_pick_files,
        false,
        CenterAction::PickWallpaperPaths,
    );
    ctx.push_button(
        row.next_rect(168.0),
        &cat.center.wp_import_pictures,
        false,
        CenterAction::ImportPicturesFolder,
    );
    row.finish_y(14.0)
}

pub(crate) fn draw_wallpaper_thumb_box(
    state: &CenterState,
    path: &Path,
    cache_w: u32,
    cache_h: u32,
    logical: Rect,
    ctx: &mut UiCtx<'_>,
) {
    let dest = mirror_rect(ctx.container_w, logical, ctx.dir);
    if let Some(bmp) = state.image_thumb(path, cache_w, cache_h) {
        ctx.scene.push(DrawOp::DrawBitmap {
            bitmap: bmp,
            dest,
            opacity: 1.0,
        });
    } else {
        ctx.scene.push(DrawOp::FillRoundedRect {
            rect: dest,
            radius: ctx.tokens.radii.sm,
            color: Color::rgb(30, 41, 59),
        });
        let mid_y = dest.y + dest.height * 0.65;
        ctx.scene.push(DrawOp::DrawLine {
            p0: Point::new(dest.x + 8.0, dest.bottom() - 8.0),
            p1: Point::new(dest.x + dest.width * 0.42, mid_y - 12.0),
            stroke_width: 1.6,
            color: ctx.tokens.accent,
        });
        ctx.scene.push(DrawOp::DrawLine {
            p0: Point::new(dest.x + dest.width * 0.42, mid_y - 12.0),
            p1: Point::new(dest.right() - 8.0, dest.bottom() - 8.0),
            stroke_width: 1.6,
            color: ctx.tokens.accent,
        });
    }
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: dest,
        radius: ctx.tokens.radii.sm,
        stroke_width: 1.0,
        color: ctx.tokens.border_subtle,
    });
}

fn draw_wallpaper_gallery(
    state: &CenterState,
    cat: &LocaleCatalog,
    body: Rect,
    mut y: f32,
    ctx: &mut UiCtx<'_>,
) -> f32 {
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(22.0)),
        &cat.center.wp_gallery_heading,
        14.0,
        true,
        ctx.tokens.text_primary,
    );
    y += ctx.line_h(24.0);
    ctx.push_text(
        Rect::new(body.x, y, body.width, ctx.line_h(20.0)),
        &cat.center.wp_drop_hint,
        11.5,
        false,
        ctx.tokens.text_secondary,
    );
    y += ctx.line_h(24.0);

    let thumb_h = 76.0;
    let card_h = gallery_card_height(ctx, thumb_h);
    let mut grid = FlowRow::new(body.x, y, body.right(), card_h, 10.0, 10.0);
    let preview_str = state.effective_preview_wallpaper_path().unwrap_or_default();

    for item in &state.available_wallpapers {
        let p_str = item.path.to_string_lossy().into_owned();
        let is_active = state.config.wallpaper.default_image.as_deref() == Some(p_str.as_str())
            && state.config.wallpaper.mode != WallpaperMode::Disabled;
        let is_previewed = preview_str == p_str;
        let meta = if is_active {
            format!("{} | {}", item.license, cat.center.active_badge)
        } else if item.night_pair_path.is_some() {
            format!("{} | Day+Night", item.license)
        } else {
            item.license.to_owned()
        };
        let path_clone = item.path.clone();
        draw_gallery_card(
            ctx,
            grid.next_rect(194.0),
            GalleryCardSpec {
                thumb_h,
                meta_text: &meta,
                button_label: &item.title,
                is_previewed,
                is_active,
                action: CenterAction::PreviewWallpaper(p_str),
            },
            |c, tr| draw_wallpaper_thumb_box(state, &path_clone, 160, 96, tr, c),
        );
    }
    grid.finish_y(16.0)
}
