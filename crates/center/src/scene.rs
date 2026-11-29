//! Shared RTL-mirrored scene builder, left navigation rail, and widget primitives for `--center`.

use deskr_features::i18n::LocaleCatalog;
use deskr_ui_kit::{
    Color, DesignTokens, DrawOp, FontWeight, FrameScene, LayoutDirection, Rect, TextAlign,
    TextDirection, TextRequest, TextStyle, mirror_rect, rendered_contrast,
};

use crate::state::{CenterAction, CenterNavTab, CenterState};
use crate::views_boxes::build_boxes_view;
use crate::views_cursors::build_cursors_view;
use crate::views_settings::build_settings_view;
use crate::views_themes::build_themes_view;
use crate::views_wallpapers::build_wallpapers_view;
use crate::views_wizard::build_wizard_scene;

/// Clickable region inside the Control Center scene.
#[derive(Debug, Clone)]
pub struct CenterHitEntry {
    /// Physical-layout DIP bounds (already RTL-mirrored).
    pub rect: Rect,
    /// Action emitted when clicked.
    pub action: CenterAction,
}

/// Shared layout context passed into Control Center view builders.
pub(crate) struct UiCtx<'a> {
    pub(crate) container_w: f32,
    pub(crate) dir: LayoutDirection,
    pub(crate) locale: &'a str,
    pub(crate) tokens: &'a DesignTokens,
    pub(crate) hovered_idx: Option<usize>,
    pub(crate) scene: &'a mut FrameScene,
    pub(crate) hits: &'a mut Vec<CenterHitEntry>,
}

/// Horizontal button/control flow layout that wraps onto subsequent rows within `max_right`.
pub(crate) struct FlowRow {
    start_x: f32,
    max_right: f32,
    x: f32,
    pub(crate) y: f32,
    row_h: f32,
    gap_x: f32,
    gap_y: f32,
}

impl FlowRow {
    pub(crate) fn new(
        start_x: f32,
        y: f32,
        max_right: f32,
        row_h: f32,
        gap_x: f32,
        gap_y: f32,
    ) -> Self {
        Self {
            start_x,
            max_right,
            x: start_x,
            y,
            row_h,
            gap_x,
            gap_y,
        }
    }

    pub(crate) fn next_rect(&mut self, width: f32) -> Rect {
        let max_w = (self.max_right - self.start_x).max(1.0);
        let w = width.min(max_w);
        if self.x > self.start_x && self.x + w > self.max_right {
            self.x = self.start_x;
            self.y += self.row_h + self.gap_y;
        }
        let rect = Rect::new(self.x, self.y, w, self.row_h);
        self.x += w + self.gap_x;
        rect
    }

    pub(crate) fn finish_y(&self, bottom_gap: f32) -> f32 {
        self.y + self.row_h + bottom_gap
    }
}

impl UiCtx<'_> {
    pub(crate) fn push_text(
        &mut self,
        logical: Rect,
        text: &str,
        size: f32,
        bold: bool,
        color: Color,
    ) {
        let rect = mirror_rect(self.container_w, logical, self.dir);
        self.scene.push(DrawOp::DrawText {
            request: TextRequest {
                text: text.to_owned(),
                bounds: rect,
                style: TextStyle {
                    font_family: self.tokens.font_family.clone(),
                    font_size: size * self.tokens.text_scale,
                    weight: if bold {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Regular
                    },
                    color,
                    align: TextAlign::Leading,
                    direction: TextDirection::from_layout(self.dir),
                    locale: self.locale.to_owned(),
                },
                single_line: true,
            },
        });
    }

    pub(crate) fn push_button(
        &mut self,
        logical: Rect,
        label: &str,
        selected: bool,
        action: CenterAction,
    ) {
        let rect = mirror_rect(self.container_w, logical, self.dir);
        let idx = self.hits.len();
        let hovered = self.hovered_idx == Some(idx);
        let bg = if selected {
            self.tokens.selected_bg
        } else if hovered {
            self.tokens.hover_bg
        } else {
            self.tokens.card_bg
        };
        let border = if selected {
            self.tokens.accent
        } else {
            self.tokens.border_subtle
        };
        self.scene.push(DrawOp::FillRoundedRect {
            rect,
            radius: self.tokens.radii.md,
            color: bg,
        });
        self.scene.push(DrawOp::StrokeRoundedRect {
            rect,
            radius: self.tokens.radii.md,
            stroke_width: if selected { 1.5 } else { 1.0 },
            color: border,
        });
        self.scene.push(DrawOp::DrawText {
            request: TextRequest {
                text: label.to_owned(),
                bounds: Rect::new(
                    rect.x + 10.0,
                    rect.y + 6.0,
                    (rect.width - 20.0).max(8.0),
                    rect.height - 12.0,
                ),
                style: TextStyle {
                    font_family: self.tokens.font_family.clone(),
                    font_size: 12.5 * self.tokens.text_scale,
                    weight: if selected {
                        FontWeight::SemiBold
                    } else {
                        FontWeight::Regular
                    },
                    color: self.tokens.text_primary,
                    align: TextAlign::Center,
                    direction: TextDirection::from_layout(self.dir),
                    locale: self.locale.to_owned(),
                },
                single_line: true,
            },
        });
        self.hits.push(CenterHitEntry { rect, action });
    }

    pub(crate) fn push_status_banner(&mut self, logical: Rect, banner: &str) {
        let surf = Color::rgb(
            self.tokens.surface_bg.r,
            self.tokens.surface_bg.g,
            self.tokens.surface_bg.b,
        );
        let fg = if rendered_contrast(self.tokens.accent, surf) >= 4.5 {
            self.tokens.accent
        } else {
            self.tokens.text_primary
        };
        self.push_text(logical, banner, 12.0, false, fg);
    }
}

/// Builds the complete Control Center [`FrameScene`] and hit-test list.
pub fn build_center_scene(
    state: &CenterState,
    width_dip: f32,
    height_dip: f32,
    scene: &mut FrameScene,
) -> Vec<CenterHitEntry> {
    let w = width_dip.max(640.0);
    let h = height_dip.max(480.0);
    let cat = state.catalog();
    let dir = cat.direction();
    let rtl = dir == LayoutDirection::Rtl;
    let mut app = state.config.appearance.clone();
    if !state.config.general.first_run_completed {
        app.theme_mode = state.wizard.theme_mode;
    }
    let tokens = DesignTokens::resolve(&app, &state.visual_snapshot(), &state.os_build, rtl);
    scene.clear_preserving_capacity(w, h, dir);
    let mut solid_bg = tokens.surface_bg;
    solid_bg.a = 255;
    scene.push(DrawOp::FillRoundedRect {
        rect: Rect::new(0.0, 0.0, w, h),
        radius: 0.0,
        color: solid_bg,
    });

    let mut hits = Vec::new();
    let mut ctx = UiCtx {
        container_w: w,
        dir,
        locale: &cat.locale,
        tokens: &tokens,
        hovered_idx: state.hovered_idx,
        scene,
        hits: &mut hits,
    };

    if !state.config.general.first_run_completed {
        build_wizard_scene(state, &cat, w, h, &mut ctx);
        return hits;
    }

    draw_left_rail(state, &cat, h, &mut ctx);
    let top_y = 20.0;
    let mut body_y = top_y - state.scroll_y;
    if state.status.as_ref().is_some_and(|s| s.safe_mode) {
        body_y = draw_safe_mode_banner(&cat, w, body_y, &mut ctx);
    }
    let body = Rect::new(212.0, body_y, (w - 232.0).max(320.0), h - top_y - 20.0);
    match state.nav {
        CenterNavTab::Boxes => build_boxes_view(state, &cat, body, &mut ctx),
        CenterNavTab::Wallpapers => build_wallpapers_view(state, &cat, body, &mut ctx),
        CenterNavTab::Themes => build_themes_view(state, &cat, body, &mut ctx),
        CenterNavTab::Cursors => build_cursors_view(state, &cat, body, &mut ctx),
        CenterNavTab::Settings => build_settings_view(state, &cat, body, &mut ctx),
    }
    hits
}

fn draw_left_rail(state: &CenterState, cat: &LocaleCatalog, h: f32, ctx: &mut UiCtx<'_>) {
    let rail = mirror_rect(ctx.container_w, Rect::new(0.0, 0.0, 192.0, h), ctx.dir);
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: rail,
        radius: 0.0,
        color: ctx.tokens.card_bg,
    });
    ctx.push_text(
        Rect::new(16.0, 20.0, 160.0, 28.0),
        &cat.center.window_title,
        15.0,
        true,
        ctx.tokens.text_primary,
    );
    let tabs = [
        (CenterNavTab::Boxes, &cat.center.nav_boxes),
        (CenterNavTab::Wallpapers, &cat.center.nav_wallpapers),
        (CenterNavTab::Themes, &cat.center.nav_themes),
        (CenterNavTab::Cursors, &cat.center.nav_cursors),
        (CenterNavTab::Settings, &cat.center.nav_settings),
    ];
    for (idx, (tab, lbl)) in tabs.into_iter().enumerate() {
        ctx.push_button(
            Rect::new(12.0, 64.0 + (idx as f32) * 44.0, 168.0, 36.0),
            lbl,
            state.nav == tab,
            CenterAction::SelectNav(tab),
        );
    }
}

fn draw_safe_mode_banner(cat: &LocaleCatalog, w: f32, y: f32, ctx: &mut UiCtx<'_>) -> f32 {
    let banner = mirror_rect(
        ctx.container_w,
        Rect::new(212.0, y, w - 232.0, 44.0),
        ctx.dir,
    );
    ctx.scene.push(DrawOp::FillRoundedRect {
        rect: banner,
        radius: ctx.tokens.radii.md,
        color: ctx.tokens.card_bg,
    });
    ctx.scene.push(DrawOp::StrokeRoundedRect {
        rect: banner,
        radius: ctx.tokens.radii.md,
        stroke_width: 1.25,
        color: ctx.tokens.warning_fg,
    });
    ctx.push_text(
        Rect::new(224.0, y + 10.0, (w - 400.0).max(160.0), 24.0),
        &cat.center.safe_mode_banner,
        12.0,
        false,
        ctx.tokens.warning_fg,
    );
    ctx.push_button(
        Rect::new(w - 172.0, y + 6.0, 144.0, 32.0),
        &cat.center.clear_safe_mode,
        false,
        CenterAction::ClearSafeMode,
    );
    y + 56.0
}

#[cfg(test)]
#[path = "scene_tests.rs"]
mod tests;
