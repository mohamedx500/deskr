//! Realistic 3-box / 60-tile English + Arabic RTL retained scene fixture for Spike S2.

use deskr_ui_kit::anim::{SpringParams, SpringState};
use deskr_ui_kit::{
    Color, DesignTokens, DrawOp, FontWeight, FrameScene, LayoutDirection, Point, Rect, TextAlign,
    TextDirection, TextRequest, TextStyle, mirror_rect,
};

pub const BOX_W: f32 = 420.0;
pub const BOX_H: f32 = 320.0;
pub const TILES_PER_BOX: usize = 20;

/// Drives 144 Hz spring animation across 3 boxes (60 item tiles total).
pub struct S2SceneDriver {
    spring: SpringState,
    params: SpringParams,
    scenes: [FrameScene; 3],
    tokens_ltr: DesignTokens,
    tokens_rtl: DesignTokens,
}

impl S2SceneDriver {
    #[must_use]
    pub fn new() -> Self {
        let accent = Color::rgb(0x00, 0x78, 0xD4);
        Self {
            spring: SpringState::settled(0.0),
            params: SpringParams::default(),
            scenes: [
                FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Ltr, 48),
                FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 48),
                FrameScene::with_capacity(BOX_W, BOX_H, LayoutDirection::Rtl, 48),
            ],
            tokens_ltr: DesignTokens::dark(accent, false),
            tokens_rtl: DesignTokens::dark(accent, true),
        }
    }

    pub fn step_frame(&mut self, frame_idx: usize, dt: f32) -> &[FrameScene; 3] {
        if frame_idx.is_multiple_of(72) {
            let next_target = if (frame_idx / 72).is_multiple_of(2) {
                12.0
            } else {
                0.0
            };
            self.spring.target = next_target;
        }
        self.spring.step(self.params, dt);
        let offset_y = self.spring.value;
        for box_idx in 0..3 {
            let rtl = box_idx > 0;
            let tokens = if rtl {
                &self.tokens_rtl
            } else {
                &self.tokens_ltr
            };
            let title = match box_idx {
                0 => "deskr 2026 - Smart Boxes",
                1 => "مرحبا deskr 2026 - الصناديق الذكية",
                _ => "Workspace - ١٢:٣٠",
            };
            let clock_badge = if rtl { "١٢:٣٠" } else { "12:30" };
            build_box_scene(
                &mut self.scenes[box_idx],
                tokens,
                title,
                clock_badge,
                offset_y,
                box_idx,
            );
        }
        &self.scenes
    }
}

fn build_box_scene(
    scene: &mut FrameScene,
    tokens: &DesignTokens,
    title: &str,
    badge: &str,
    anim_y: f32,
    box_idx: usize,
) {
    let dir = if tokens.rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    scene.clear_preserving_capacity(BOX_W, BOX_H, dir);
    let card_rect = Rect::new(0.0, 0.0, BOX_W, BOX_H);
    scene.push(DrawOp::FillRoundedRect {
        rect: card_rect,
        radius: tokens.radii.lg,
        color: tokens.surface_bg,
    });
    scene.push(DrawOp::StrokeRoundedRect {
        rect: Rect::new(0.5, 0.5, BOX_W - 1.0, BOX_H - 1.0),
        radius: tokens.radii.lg,
        stroke_width: 1.0,
        color: tokens.border_subtle,
    });

    push_header_and_tabs(scene, tokens, dir, title, badge);
    push_tile_grid(scene, tokens, dir, anim_y, box_idx);
}

fn push_header_and_tabs(
    scene: &mut FrameScene,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    title: &str,
    badge: &str,
) {
    let title_rect = mirror_rect(BOX_W, Rect::new(16.0, 12.0, 290.0, 24.0), dir);
    let badge_rect = mirror_rect(BOX_W, Rect::new(320.0, 12.0, 84.0, 24.0), dir);
    let text_dir = TextDirection::from_layout(dir);
    let locale = if tokens.rtl { "ar" } else { "en-US" };

    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: title.to_owned(),
            bounds: title_rect,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 14.0,
                weight: FontWeight::SemiBold,
                color: tokens.text_primary,
                align: TextAlign::Leading,
                direction: text_dir,
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });
    scene.push(DrawOp::DrawText {
        request: TextRequest {
            text: badge.to_owned(),
            bounds: badge_rect,
            style: TextStyle {
                font_family: tokens.font_family.clone(),
                font_size: 13.0,
                weight: FontWeight::Regular,
                color: tokens.text_secondary,
                align: TextAlign::Trailing,
                direction: text_dir,
                locale: locale.to_owned(),
            },
            single_line: true,
        },
    });

    for tab in 0..2 {
        let x = 16.0 + (tab as f32) * 96.0;
        let tab_rect = mirror_rect(BOX_W, Rect::new(x, 42.0, 88.0, 24.0), dir);
        let fill = if tab == 0 {
            tokens.accent
        } else {
            tokens.card_bg
        };
        scene.push(DrawOp::FillRoundedRect {
            rect: tab_rect,
            radius: tokens.radii.sm,
            color: fill,
        });
    }
}

fn push_tile_grid(
    scene: &mut FrameScene,
    tokens: &DesignTokens,
    dir: LayoutDirection,
    anim_y: f32,
    box_idx: usize,
) {
    scene.push(DrawOp::PushClip {
        rect: Rect::new(12.0, 74.0, BOX_W - 24.0, BOX_H - 86.0),
    });
    scene.push(DrawOp::PushTransform {
        offset: Point::new(0.0, anim_y * 0.25),
        scale: 1.0,
    });
    let locale = if tokens.rtl { "ar" } else { "en-US" };
    let text_dir = TextDirection::from_layout(dir);

    for i in 0..TILES_PER_BOX {
        let col = (i % 5) as f32;
        let row = (i / 5) as f32;
        let tile = mirror_rect(
            BOX_W,
            Rect::new(16.0 + col * 78.0, 78.0 + row * 58.0, 72.0, 50.0),
            dir,
        );
        scene.push(DrawOp::FillRoundedRect {
            rect: tile,
            radius: tokens.radii.md,
            color: tokens.card_bg,
        });
        let label = if tokens.rtl {
            format!("ملف {}", box_idx * TILES_PER_BOX + i + 1)
        } else {
            format!("Item {}", box_idx * TILES_PER_BOX + i + 1)
        };
        scene.push(DrawOp::DrawText {
            request: TextRequest {
                text: label,
                bounds: Rect::new(tile.x + 6.0, tile.y + 16.0, tile.width - 12.0, 20.0),
                style: TextStyle {
                    font_family: tokens.font_family.clone(),
                    font_size: 11.0,
                    weight: FontWeight::Regular,
                    color: tokens.text_primary,
                    align: TextAlign::Center,
                    direction: text_dir,
                    locale: locale.to_owned(),
                },
                single_line: true,
            },
        });
    }
    scene.push(DrawOp::PopTransform);
    scene.push(DrawOp::PopClip);
}
