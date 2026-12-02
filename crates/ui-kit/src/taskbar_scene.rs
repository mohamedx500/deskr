//! Pure backend-agnostic Direct2D scene & hit map for Deskr's zero-injection Taskbar/Dock surface.

use deskr_core::{TaskbarAlignment, TaskbarStylePreset};

use crate::LayoutDirection;
use crate::geometry::{Point, Rect};
use crate::scene::{BitmapId, DrawOp, FrameScene};
use crate::taskbar_scene_styles::{
    TaskbarVisualStyle, draw_bar_container, draw_button_plate, resolve_taskbar_style,
};
use crate::text::{FontWeight, TextAlign, TextDirection, TextRequest, TextStyle};
use crate::tokens::{Color, DesignTokens};

/// Recommended height of the Deskr Taskbar/Dock surface in DIPs.
pub const TASKBAR_HEIGHT_DIP: f32 = 48.0;

/// Single pinned or live-running taskbar app button.
#[derive(Debug, Clone)]
pub struct TaskbarAppView<'a> {
    /// Display title (tooltip / fallback monogram).
    pub title: &'a str,
    /// Optional uploaded GPU icon handle.
    pub icon: Option<BitmapId>,
    /// True when the app has a live window running.
    pub is_running: bool,
    /// True when the app window is currently foreground/active.
    pub is_active: bool,
}

/// Live system status block rendered on the tray end of the Deskr Taskbar.
#[derive(Debug, Clone, Default)]
pub struct TaskbarStatusView<'a> {
    /// Formatted local time (e.g. `"2:47 AM"` or `"14:47"`).
    pub time_text: &'a str,
    /// Formatted local date (e.g. `"12/2/2026"`).
    pub date_text: &'a str,
    /// Active keyboard input language code (e.g. `"ENG"` or `"AR"`).
    pub input_lang: &'a str,
    /// True when the user has toggled "Peek Native Tray" ON.
    pub peek_tray_active: bool,
}

/// Interactive hit target inside the Deskr Taskbar surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarHitTarget {
    /// Opens/toggles Deskr Start Menu (or native Start when `InitialSetting`).
    StartButton,
    /// Focuses, minimizes, or launches app index `usize`.
    AppButton(usize),
    /// 1-click toggle revealing Windows' native `Shell_TrayWnd` notification area.
    PeekNativeTray,
    /// Displays/switches keyboard input language hint.
    InputLang,
    /// Opens Windows Quick Settings / Audio & Network controls.
    QuickSettings,
    /// Opens Windows Notifications / Calendar center.
    ClockNotifications,
}

/// Hit region mapping a logical DIP rect to a [`TaskbarHitTarget`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TaskbarHitRegion {
    /// Hit rectangle in surface-local DIPs.
    pub rect: Rect,
    /// Target action when clicked.
    pub target: TaskbarHitTarget,
}

/// Immutable input snapshot for building a Deskr Taskbar/Dock frame.
pub struct TaskbarSceneInput<'a> {
    /// Surface width in DIPs.
    pub width_dip: f32,
    /// Surface height in DIPs.
    pub height_dip: f32,
    /// Active Taskbar Styler preset.
    pub preset: TaskbarStylePreset,
    /// Alignment (`Left` or `Center`).
    pub alignment: TaskbarAlignment,
    /// Custom opacity percentage (`0..=100`).
    pub opacity_pct: u8,
    /// Optional custom tint RGB (`0x00RRGGBB`).
    pub tint_rgb: Option<u32>,
    /// Ordered pinned + running apps.
    pub apps: &'a [TaskbarAppView<'a>],
    /// Live clock/date/language/peek status.
    pub status: TaskbarStatusView<'a>,
    /// Currently hovered hit target, if any.
    pub hovered: Option<TaskbarHitTarget>,
    /// True when Deskr Start Menu is currently open.
    pub start_open: bool,
}

/// Builds a complete Direct2D [`FrameScene`] and hit map for Deskr's Taskbar/Dock surface.
#[must_use]
pub fn build_taskbar_scene(
    input: &TaskbarSceneInput<'_>,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) -> Vec<TaskbarHitRegion> {
    let w = input.width_dip.max(320.0);
    let h = input.height_dip.max(36.0);
    scene.clear_preserving_capacity(w, h, dir);
    let style = resolve_taskbar_style(input.preset, input.opacity_pct, input.tint_rgb, tokens);
    let mut hits = Vec::with_capacity(input.apps.len() + 6);

    let max_apps = ((w - 340.0) / 44.0).floor().max(1.0) as usize;
    let visible_apps = &input.apps[..input.apps.len().min(max_apps)];
    let btn_sz = 38.0;
    let gap = 4.0;
    let apps_group_w = (visible_apps.len() + 1) as f32 * (btn_sz + gap) + 8.0;
    let tray_w = 212.0;

    let bar_y = if style.floating_island || style.bubbles { 3.0 } else { 0.0 };
    let bar_h = h - bar_y - if style.floating_island || style.bubbles { 3.0 } else { 0.0 };
    let group_x = match input.alignment {
        TaskbarAlignment::Left => 12.0,
        TaskbarAlignment::Center => ((w - apps_group_w) * 0.5).clamp(12.0, (w - tray_w - apps_group_w - 16.0).max(12.0)),
    };
    let tray_x = (w - tray_w - 10.0).max(group_x + apps_group_w + 8.0);
    draw_taskbar_backdrop(w, h, group_x, apps_group_w, tray_x, tray_w, bar_y, bar_h, &style, scene);

    let item_y = bar_y + (bar_h - btn_sz) * 0.5;
    let start_rect = Rect::new(group_x + 4.0, item_y, btn_sz, btn_sz);
    draw_start_button(start_rect, input.start_open, input.hovered == Some(TaskbarHitTarget::StartButton), &style, tokens, scene);
    hits.push(TaskbarHitRegion { rect: start_rect, target: TaskbarHitTarget::StartButton });

    for (idx, app) in visible_apps.iter().enumerate() {
        let bx = start_rect.right() + gap + idx as f32 * (btn_sz + gap);
        let r = Rect::new(bx, item_y, btn_sz, btn_sz);
        let hov = input.hovered == Some(TaskbarHitTarget::AppButton(idx));
        draw_app_button(r, app, hov, &style, tokens, dir, locale, scene);
        hits.push(TaskbarHitRegion { rect: r, target: TaskbarHitTarget::AppButton(idx) });
    }
    draw_tray_cluster(
        Rect::new(tray_x, bar_y, tray_w, bar_h),
        &input.status, input.hovered, &style, tokens, dir, locale, scene, &mut hits,
    );
    hits
}

#[allow(clippy::too_many_arguments)]
fn draw_taskbar_backdrop(
    w: f32,
    h: f32,
    group_x: f32,
    apps_group_w: f32,
    tray_x: f32,
    tray_w: f32,
    bar_y: f32,
    bar_h: f32,
    style: &TaskbarVisualStyle,
    scene: &mut FrameScene,
) {
    if style.bubbles {
        draw_bar_container(Rect::new(group_x - 6.0, bar_y, apps_group_w + 12.0, bar_h), style, scene);
        draw_bar_container(Rect::new(tray_x, bar_y, tray_w, bar_h), style, scene);
    } else if style.floating_island {
        let dock_x = (group_x - 10.0).max(8.0);
        let dock_w = (apps_group_w + 20.0).min(tray_x - dock_x - 10.0);
        draw_bar_container(Rect::new(dock_x, bar_y, dock_w.max(80.0), bar_h), style, scene);
        draw_bar_container(Rect::new(tray_x, bar_y, tray_w, bar_h), style, scene);
    } else {
        draw_bar_container(Rect::new(0.0, 0.0, w, h), style, scene);
    }
}

fn draw_start_button(
    rect: Rect,
    open: bool,
    hovered: bool,
    style: &TaskbarVisualStyle,
    tokens: &DesignTokens,
    scene: &mut FrameScene,
) {
    draw_button_plate(rect, open, hovered, style, scene);
    let q = 7.0;
    let g = 2.0;
    let sx = rect.x + (rect.width - (q * 2.0 + g)) * 0.5;
    let sy = rect.y + (rect.height - (q * 2.0 + g)) * 0.5;
    let col = if open { tokens.accent } else { style.text_primary };
    for (dx, dy) in [(0.0, 0.0), (q + g, 0.0), (0.0, q + g), (q + g, q + g)] {
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(sx + dx, sy + dy, q, q),
            radius: 1.5,
            color: col,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_app_button(
    rect: Rect,
    app: &TaskbarAppView<'_>,
    hovered: bool,
    style: &TaskbarVisualStyle,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
) {
    draw_button_plate(rect, app.is_active, hovered, style, scene);
    let icon_sz = 22.0;
    let ir = Rect::new(
        rect.x + (rect.width - icon_sz) * 0.5,
        rect.y + (rect.height - icon_sz) * 0.5 - 1.0,
        icon_sz,
        icon_sz,
    );
    if let Some(bmp) = app.icon {
        scene.push(DrawOp::DrawBitmap { bitmap: bmp, dest: ir, opacity: 1.0 });
    } else {
        let initial = app.title.chars().next().unwrap_or('A').to_uppercase().to_string();
        scene.push(DrawOp::FillRoundedRect {
            rect: ir,
            radius: 6.0,
            color: Color::rgba(tokens.accent.r, tokens.accent.g, tokens.accent.b, 84),
        });
        push_tb_text(&initial, ir, 11.0, FontWeight::SemiBold, style.text_primary, TextAlign::Center, tokens, dir, locale, scene);
    }
    if app.is_running {
        let pill_w = if app.is_active { 14.0 } else { 6.0 };
        let px = rect.x + (rect.width - pill_w) * 0.5;
        let py = rect.bottom() - 3.5;
        scene.push(DrawOp::FillRoundedRect {
            rect: Rect::new(px, py, pill_w, 2.5),
            radius: 1.25,
            color: if app.is_active { tokens.accent } else { style.text_muted },
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tray_cluster(
    tray: Rect,
    status: &TaskbarStatusView<'_>,
    hovered: Option<TaskbarHitTarget>,
    style: &TaskbarVisualStyle,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    locale: &str,
    scene: &mut FrameScene,
    hits: &mut Vec<TaskbarHitRegion>,
) {
    let py = tray.y + 4.0;
    let ph = (tray.height - 8.0).max(24.0);
    // 1. 1-click Peek Native Tray button (chevron)
    let peek_r = Rect::new(tray.x + 6.0, py, 28.0, ph);
    draw_button_plate(peek_r, status.peek_tray_active, hovered == Some(TaskbarHitTarget::PeekNativeTray), style, scene);
    let cx = peek_r.x + peek_r.width * 0.5;
    let cy = peek_r.y + peek_r.height * 0.5;
    let chev_col = if status.peek_tray_active { tokens.accent } else { style.text_primary };
    scene.push(DrawOp::DrawLine { p0: Point::new(cx - 4.5, cy + 2.0), p1: Point::new(cx, cy - 2.5), stroke_width: 1.5, color: chev_col });
    scene.push(DrawOp::DrawLine { p0: Point::new(cx, cy - 2.5), p1: Point::new(cx + 4.5, cy + 2.0), stroke_width: 1.5, color: chev_col });
    hits.push(TaskbarHitRegion { rect: peek_r, target: TaskbarHitTarget::PeekNativeTray });

    // 2. Active Keyboard Input Language (`ENG`/`AR`)
    let lang_r = Rect::new(peek_r.right() + 2.0, py, 36.0, ph);
    draw_button_plate(lang_r, false, hovered == Some(TaskbarHitTarget::InputLang), style, scene);
    push_tb_text(status.input_lang, Rect::new(lang_r.x, lang_r.y + (ph - 15.0) * 0.5, lang_r.width, 16.0), 11.0, FontWeight::SemiBold, style.text_primary, TextAlign::Center, tokens, dir, locale, scene);
    hits.push(TaskbarHitRegion { rect: lang_r, target: TaskbarHitTarget::InputLang });

    // 3. Quick Settings (Audio/Network glyphs)
    let qs_r = Rect::new(lang_r.right() + 2.0, py, 48.0, ph);
    draw_button_plate(qs_r, false, hovered == Some(TaskbarHitTarget::QuickSettings), style, scene);
    let qy = qs_r.y + ph * 0.5;
    scene.push(DrawOp::StrokeCircle { center: Point::new(qs_r.x + 15.0, qy), radius: 5.5, stroke_width: 1.3, color: style.text_primary });
    scene.push(DrawOp::DrawLine { p0: Point::new(qs_r.x + 28.0, qy + 3.0), p1: Point::new(qs_r.x + 28.0, qy - 3.0), stroke_width: 1.6, color: style.text_primary });
    scene.push(DrawOp::DrawLine { p0: Point::new(qs_r.x + 33.0, qy + 3.0), p1: Point::new(qs_r.x + 33.0, qy - 5.0), stroke_width: 1.6, color: style.text_primary });
    scene.push(DrawOp::DrawLine { p0: Point::new(qs_r.x + 38.0, qy + 3.0), p1: Point::new(qs_r.x + 38.0, qy - 7.0), stroke_width: 1.6, color: style.text_primary });
    hits.push(TaskbarHitRegion { rect: qs_r, target: TaskbarHitTarget::QuickSettings });

    // 4. Live Clock & Date
    let clk_r = Rect::new(qs_r.right() + 4.0, py, (tray.right() - qs_r.right() - 10.0).max(66.0), ph);
    draw_button_plate(clk_r, false, hovered == Some(TaskbarHitTarget::ClockNotifications), style, scene);
    push_tb_text(status.time_text, Rect::new(clk_r.x, clk_r.y + 2.0, clk_r.width - 4.0, 15.0), 11.5, FontWeight::SemiBold, style.text_primary, TextAlign::Trailing, tokens, dir, locale, scene);
    push_tb_text(status.date_text, Rect::new(clk_r.x, clk_r.y + 17.0, clk_r.width - 4.0, 14.0), 10.0, FontWeight::Regular, style.text_muted, TextAlign::Trailing, tokens, dir, locale, scene);
    hits.push(TaskbarHitRegion { rect: clk_r, target: TaskbarHitTarget::ClockNotifications });
}

#[allow(clippy::too_many_arguments)]
fn push_tb_text(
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
    fn taskbar_scene_builds_all_14_presets_with_tray_peek_lang_and_clock() {
        let tokens = DesignTokens::dark(Color::rgb(0x38, 0xBD, 0xF8), false);
        let apps = [
            TaskbarAppView { title: "Explorer", icon: None, is_running: true, is_active: true },
            TaskbarAppView { title: "Terminal", icon: None, is_running: true, is_active: false },
        ];
        let mut scene = FrameScene::default();
        for preset in TaskbarStylePreset::ALL {
            let hits = build_taskbar_scene(
                &TaskbarSceneInput {
                    width_dip: 1920.0,
                    height_dip: TASKBAR_HEIGHT_DIP,
                    preset,
                    alignment: TaskbarAlignment::Center,
                    opacity_pct: 82,
                    tint_rgb: None,
                    apps: &apps,
                    status: TaskbarStatusView {
                        time_text: "2:47 AM",
                        date_text: "12/2/2026",
                        input_lang: "ENG",
                        peek_tray_active: false,
                    },
                    hovered: Some(TaskbarHitTarget::StartButton),
                    start_open: false,
                },
                &tokens,
                LayoutDirection::Ltr,
                "en-US",
                &mut scene,
            );
            assert!(scene.validate().is_ok());
            assert!(hits.iter().any(|h| h.target == TaskbarHitTarget::StartButton));
            assert!(hits.iter().any(|h| h.target == TaskbarHitTarget::PeekNativeTray));
            assert!(hits.iter().any(|h| h.target == TaskbarHitTarget::InputLang));
            assert!(hits.iter().any(|h| h.target == TaskbarHitTarget::QuickSettings));
            assert!(hits.iter().any(|h| h.target == TaskbarHitTarget::ClockNotifications));
        }
    }
}
