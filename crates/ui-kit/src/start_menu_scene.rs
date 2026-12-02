//! Pure backend-agnostic Direct2D scene & hit map for Deskr's zero-injection Start Launcher surface.

use deskr_core::StartMenuStylePreset;

use crate::LayoutDirection;
use crate::geometry::Rect;
use crate::scene::{BitmapId, DrawOp, FrameScene};
pub use crate::start_menu_layouts::start_menu_dimensions_dip;
use crate::start_menu_layouts::{StartLayoutMode, StartVisualSpec, resolve_start_visual};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};

/// Single application or shortcut entry displayed in the Start Launcher.
#[derive(Debug, Clone)]
pub struct StartAppView<'a> {
    /// Display name shown under/beside the tile.
    pub title: &'a str,
    /// Optional uploaded GPU icon handle.
    pub icon: Option<BitmapId>,
}

/// Quick-folder shortcut kind in the footer / University rail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartFolderKind {
    /// User Documents folder.
    Documents,
    /// User Downloads folder.
    Downloads,
    /// User Pictures folder.
    Pictures,
    /// Windows Settings (`ms-settings:`).
    Settings,
}

/// Power button action inside the Start Launcher footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartPowerKind {
    /// Locks the current Windows workstation (`LockWorkStation`).
    Lock,
    /// Opens Windows Power / Shut Down dialog safely.
    PowerMenu,
}

/// Interactive hit target inside the Deskr Start Menu surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartMenuHitTarget {
    /// Search input bar.
    SearchBox,
    /// App index inside `apps` (filtered search results or pinned grid).
    AppItem(usize),
    /// Recent file index inside `recent`.
    RecentItem(usize),
    /// Quick-folder shortcut.
    Folder(StartFolderKind),
    /// Footer power/lock trigger.
    Power(StartPowerKind),
}

/// Hit region mapping a logical DIP rect to a [`StartMenuHitTarget`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StartMenuHitRegion {
    /// Hit rectangle in surface-local DIPs.
    pub rect: Rect,
    /// Action triggered on click.
    pub target: StartMenuHitTarget,
}

/// Complete immutable input snapshot for building a Start Menu frame.
pub struct StartMenuSceneInput<'a> {
    /// Active Start Menu preset.
    pub preset: StartMenuStylePreset,
    /// Live keyboard search query typed by the user.
    pub search_query: &'a str,
    /// Matching or pinned applications to display.
    pub apps: &'a [StartAppView<'a>],
    /// Recent documents / shortcuts.
    pub recent: &'a [StartAppView<'a>],
    /// Current Windows user display name.
    pub user_name: &'a str,
    /// Keyboard-selected app index (`Enter` launches it).
    pub selected_app: usize,
    /// Currently hovered hit target.
    pub hovered: Option<StartMenuHitTarget>,
}

/// Builds a complete Direct2D [`FrameScene`] and hit map for Deskr's Start Launcher surface.
#[must_use]
pub fn build_start_menu_scene(
    input: &StartMenuSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) -> Vec<StartMenuHitRegion> {
    let spec = resolve_start_visual(input.preset, tokens);
    scene.clear_preserving_capacity(spec.width_dip, spec.height_dip, dir);
    let mut hits = Vec::with_capacity(input.apps.len() + input.recent.len() + 8);
    let outer = Rect::new(1.0, 1.0, spec.width_dip - 2.0, spec.height_dip - 2.0);
    scene.push(DrawOp::FillRoundedRect { rect: outer, radius: spec.radius, color: spec.bg });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: outer,
        radius: spec.radius,
        stroke_width: 1.0,
        color: spec.border,
    });

    let pad = 18.0;
    let footer_h = 44.0;
    let footer_r = Rect::new(pad, spec.height_dip - footer_h - 6.0, spec.width_dip - pad * 2.0, footer_h);
    let search_h = 36.0;
    let search_bottom = matches!(spec.layout, StartLayoutMode::Stacked { search_bottom: true, .. });
    let search_y = if search_bottom { footer_r.y - search_h - 10.0 } else { pad };
    let search_r = Rect::new(pad, search_y, spec.width_dip - pad * 2.0, search_h);
    draw_search_bar(search_r, input.search_query, &spec, tokens, dir, locale, scene);
    hits.push(StartMenuHitRegion { rect: search_r, target: StartMenuHitTarget::SearchBox });

    let body_y = if search_bottom { pad } else { search_r.bottom() + 14.0 };
    let body_bottom = if search_bottom { search_r.y - 12.0 } else { footer_r.y - 10.0 };
    let body = Rect::new(pad, body_y, spec.width_dip - pad * 2.0, (body_bottom - body_y).max(120.0));

    match spec.layout {
        StartLayoutMode::Stacked { show_recent, .. } => {
            draw_stacked_body(body, show_recent && input.search_query.is_empty(), input, &spec, tokens, dir, locale, scene, &mut hits);
        }
        StartLayoutMode::SideBySide { reversed, minimal } => {
            draw_side_by_side_body(body, reversed, minimal, input, &spec, tokens, dir, locale, scene, &mut hits);
        }
        StartLayoutMode::University => {
            draw_university_body(body, input, &spec, tokens, dir, locale, scene, &mut hits);
        }
    }
    draw_footer(footer_r, input.user_name, input.hovered, &spec, tokens, dir, locale, scene, &mut hits);
    hits
}

fn draw_search_bar(
    rect: Rect,
    query: &str,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    let rad = rect.height * 0.5;
    scene.push(DrawOp::FillRoundedRect { rect, radius: rad, color: spec.search_bg });
    scene.push(DrawOp::StrokeRoundedRect { rect, radius: rad, stroke_width: 1.0, color: spec.accent });
    let text = if query.is_empty() { "Type to search apps..." } else { query };
    let color = if query.is_empty() { spec.text_muted } else { spec.text_primary };
    push_sm_text(text, Rect::new(rect.x + 14.0, rect.y + 9.0, rect.width - 28.0, 20.0), 13.0, FontWeight::Regular, color, TextAlign::Leading, tokens, dir, locale, scene);
}

#[allow(clippy::too_many_arguments)]
fn draw_stacked_body(
    body: Rect,
    show_recent: bool,
    input: &StartMenuSceneInput<'_>,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<StartMenuHitRegion>,
) {
    let pin_h = if show_recent { body.height * 0.64 } else { body.height };
    let heading = if input.search_query.is_empty() { "Pinned Apps" } else { "Search Results" };
    push_sm_text(heading, Rect::new(body.x, body.y, body.width, 18.0), 12.0, FontWeight::SemiBold, spec.text_muted, TextAlign::Leading, tokens, dir, locale, scene);
    let grid = Rect::new(body.x, body.y + 22.0, body.width, (pin_h - 24.0).max(80.0));
    draw_app_grid(grid, 6, input, spec, tokens, dir, locale, scene, hits);
    if show_recent {
        let rec_y = body.y + pin_h + 6.0;
        push_sm_text("Recommended", Rect::new(body.x, rec_y, body.width, 18.0), 12.0, FontWeight::SemiBold, spec.text_muted, TextAlign::Leading, tokens, dir, locale, scene);
        draw_recent_list(Rect::new(body.x, rec_y + 22.0, body.width, (body.bottom() - rec_y - 22.0).max(40.0)), 2, input, spec, tokens, dir, locale, scene, hits);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_side_by_side_body(
    body: Rect,
    reversed: bool,
    minimal: bool,
    input: &StartMenuSceneInput<'_>,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<StartMenuHitRegion>,
) {
    let gap = 14.0;
    let left_w = body.width * 0.56;
    let right_w = body.width - left_w - gap;
    let (pin_r, rec_r) = if reversed {
        (Rect::new(body.x + right_w + gap, body.y, left_w, body.height), Rect::new(body.x, body.y, right_w, body.height))
    } else {
        (Rect::new(body.x, body.y, left_w, body.height), Rect::new(body.x + left_w + gap, body.y, right_w, body.height))
    };
    if !minimal {
        push_sm_text("Pinned", Rect::new(pin_r.x, pin_r.y, pin_r.width, 18.0), 12.0, FontWeight::SemiBold, spec.text_muted, TextAlign::Leading, tokens, dir, locale, scene);
        push_sm_text("Recent", Rect::new(rec_r.x, rec_r.y, rec_r.width, 18.0), 12.0, FontWeight::SemiBold, spec.text_muted, TextAlign::Leading, tokens, dir, locale, scene);
    }
    let top_off = if minimal { 4.0 } else { 22.0 };
    draw_app_grid(Rect::new(pin_r.x, pin_r.y + top_off, pin_r.width, pin_r.height - top_off), 4, input, spec, tokens, dir, locale, scene, hits);
    draw_recent_list(Rect::new(rec_r.x, rec_r.y + top_off, rec_r.width, rec_r.height - top_off), 1, input, spec, tokens, dir, locale, scene, hits);
}

#[allow(clippy::too_many_arguments)]
fn draw_university_body(
    body: Rect,
    input: &StartMenuSceneInput<'_>,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<StartMenuHitRegion>,
) {
    let rail_w = 128.0;
    let gap = 12.0;
    let rail = Rect::new(body.x, body.y, rail_w, body.height);
    scene.push(DrawOp::FillRoundedRect { rect: rail, radius: 10.0, color: spec.card });
    let folders = [
        (StartFolderKind::Documents, "Documents"),
        (StartFolderKind::Downloads, "Downloads"),
        (StartFolderKind::Pictures, "Pictures"),
        (StartFolderKind::Settings, "Settings"),
    ];
    for (idx, (kind, label)) in folders.iter().enumerate() {
        let fr = Rect::new(rail.x + 6.0, rail.y + 8.0 + idx as f32 * 36.0, rail.width - 12.0, 30.0);
        if input.hovered == Some(StartMenuHitTarget::Folder(*kind)) {
            scene.push(DrawOp::FillRoundedRect { rect: fr, radius: 7.0, color: spec.card_hover });
        }
        push_sm_text(label, Rect::new(fr.x + 10.0, fr.y + 7.0, fr.width - 16.0, 18.0), 12.0, FontWeight::SemiBold, spec.text_primary, TextAlign::Leading, tokens, dir, locale, scene);
        hits.push(StartMenuHitRegion { rect: fr, target: StartMenuHitTarget::Folder(*kind) });
    }
    let rest = Rect::new(rail.right() + gap, body.y, body.width - rail_w - gap, body.height);
    draw_side_by_side_body(rest, false, false, input, spec, tokens, dir, locale, scene, hits);
}

#[allow(clippy::too_many_arguments)]
fn draw_app_grid(
    area: Rect,
    cols: usize,
    input: &StartMenuSceneInput<'_>,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<StartMenuHitRegion>,
) {
    let cell_w = (area.width / cols as f32).max(56.0);
    let cell_h = 74.0;
    let rows = (area.height / cell_h).floor().max(1.0) as usize;
    for (idx, app) in input.apps.iter().take(cols * rows).enumerate() {
        let r = Rect::new(area.x + (idx % cols) as f32 * cell_w + 3.0, area.y + (idx / cols) as f32 * cell_h + 3.0, cell_w - 6.0, cell_h - 6.0);
        let selected = idx == input.selected_app;
        let hovered = input.hovered == Some(StartMenuHitTarget::AppItem(idx));
        if selected || hovered {
            scene.push(DrawOp::FillRoundedRect { rect: r, radius: 10.0, color: spec.card_hover });
            if selected {
                scene.push(DrawOp::StrokeRoundedRect { rect: r, radius: 10.0, stroke_width: 1.0, color: spec.accent });
            }
        }
        let icon_r = Rect::new(r.x + (r.width - 30.0) * 0.5, r.y + 6.0, 30.0, 30.0);
        if let Some(bmp) = app.icon {
            scene.push(DrawOp::DrawBitmap { bitmap: bmp, dest: icon_r, opacity: 1.0 });
        } else {
            let init = app.title.chars().next().unwrap_or('A').to_uppercase().to_string();
            scene.push(DrawOp::FillRoundedRect { rect: icon_r, radius: 8.0, color: spec.card });
            push_sm_text(&init, Rect::new(icon_r.x, icon_r.y + 6.0, icon_r.width, 18.0), 12.0, FontWeight::SemiBold, spec.accent, TextAlign::Center, tokens, dir, locale, scene);
        }
        push_sm_text(app.title, Rect::new(r.x + 2.0, icon_r.bottom() + 4.0, r.width - 4.0, 22.0), 10.5, FontWeight::Regular, spec.text_primary, TextAlign::Center, tokens, dir, locale, scene);
        hits.push(StartMenuHitRegion { rect: r, target: StartMenuHitTarget::AppItem(idx) });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_recent_list(
    area: Rect,
    cols: usize,
    input: &StartMenuSceneInput<'_>,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<StartMenuHitRegion>,
) {
    let row_h = 34.0;
    let rows = (area.height / row_h).floor().max(1.0) as usize;
    let col_w = (area.width / cols as f32).max(120.0);
    for (idx, item) in input.recent.iter().take(cols * rows).enumerate() {
        let r = Rect::new(area.x + (idx % cols) as f32 * col_w + 2.0, area.y + (idx / cols) as f32 * row_h + 2.0, col_w - 4.0, row_h - 4.0);
        let hovered = input.hovered == Some(StartMenuHitTarget::RecentItem(idx));
        scene.push(DrawOp::FillRoundedRect { rect: r, radius: 7.0, color: if hovered { spec.card_hover } else { spec.card } });
        push_sm_text(item.title, Rect::new(r.x + 10.0, r.y + 7.0, r.width - 18.0, 18.0), 11.5, FontWeight::Regular, spec.text_primary, TextAlign::Leading, tokens, dir, locale, scene);
        hits.push(StartMenuHitRegion { rect: r, target: StartMenuHitTarget::RecentItem(idx) });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_footer(
    footer: Rect,
    user_name: &str,
    hovered: Option<StartMenuHitTarget>,
    spec: &StartVisualSpec,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<StartMenuHitRegion>,
) {
    scene.push(DrawOp::FillRoundedRect { rect: footer, radius: 10.0, color: spec.card });
    push_sm_text(user_name, Rect::new(footer.x + 12.0, footer.y + 13.0, 180.0, 18.0), 12.0, FontWeight::SemiBold, spec.text_primary, TextAlign::Leading, tokens, dir, locale, scene);
    let lock_r = Rect::new(footer.right() - 146.0, footer.y + 7.0, 64.0, 30.0);
    let pwr_r = Rect::new(footer.right() - 74.0, footer.y + 7.0, 66.0, 30.0);
    for (r, label, kind) in [(lock_r, "Lock", StartPowerKind::Lock), (pwr_r, "Power", StartPowerKind::PowerMenu)] {
        if hovered == Some(StartMenuHitTarget::Power(kind)) {
            scene.push(DrawOp::FillRoundedRect { rect: r, radius: 7.0, color: spec.card_hover });
        }
        push_sm_text(label, Rect::new(r.x, r.y + 7.0, r.width, 16.0), 11.5, FontWeight::SemiBold, spec.text_primary, TextAlign::Center, tokens, dir, locale, scene);
        hits.push(StartMenuHitRegion { rect: r, target: StartMenuHitTarget::Power(kind) });
    }
}

#[allow(clippy::too_many_arguments)]
fn push_sm_text(
    text: &str,
    bounds: Rect,
    size: f32,
    weight: FontWeight,
    color: Color,
    align: TextAlign,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: text.to_owned(),
            bounds,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: size * tokens.text_scale,
                weight,
                color,
                align,
                direction: TextDirection::from_layout(dir),
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_menu_scene_renders_all_presets_with_distinct_layouts() {
        let tokens = DesignTokens::dark(Color::rgb(0x38, 0xBD, 0xF8), false);
        let apps = [StartAppView { title: "Terminal", icon: None }, StartAppView { title: "Notes", icon: None }];
        let recent = [StartAppView { title: "Report.pdf", icon: None }];
        let mut scene = FrameScene::default();
        for preset in StartMenuStylePreset::ALL {
            let hits = build_start_menu_scene(
                &StartMenuSceneInput {
                    preset,
                    search_query: "",
                    apps: &apps,
                    recent: &recent,
                    user_name: "Deskr User",
                    selected_app: 0,
                    hovered: None,
                },
                &tokens,
                LayoutDirection::Ltr,
                "en-US",
                &mut scene,
            );
            assert!(scene.validate().is_ok());
            assert!(hits.iter().any(|h| h.target == StartMenuHitTarget::SearchBox));
            if preset == StartMenuStylePreset::NoRecommended {
                assert!(hits.iter().all(|h| !matches!(h.target, StartMenuHitTarget::RecentItem(_))));
            }
            if preset == StartMenuStylePreset::UniversityMenu {
                assert!(hits.iter().any(|h| matches!(h.target, StartMenuHitTarget::Folder(_))));
            }
        }
    }
}
