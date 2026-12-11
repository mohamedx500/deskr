use deskr_core::config::AppearanceConfig;
use deskr_core::{
    BoxId, BoxViewKind, IconSize, ItemId, TabId, ThemeMode, TitleVisibility, ViewMode,
};

use super::*;
use crate::geometry::Point;
use crate::tokens::{Color, DesignTokens};
use crate::tokens_contrast::{blend_over, rendered_contrast};
use crate::tokens_resolve::{OsVisualSnapshot, contrast_ratio};

const TEST_ACCENTS: [u32; 6] = [0x0078D4, 0xFFFFFF, 0x000000, 0xFFFF00, 0xFF0000, 0x0000FF];

fn sample_color_input(box_color_rgb: Option<u32>) -> BoxSceneInput<'static> {
    BoxSceneInput {
        box_id: BoxId(1),
        title: "Swatch",
        width: 320.0,
        height: 240.0,
        animated_height: 240.0,
        surface_opacity: 0.9,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: false,
        box_color_rgb,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs: &[],
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items: &[],
        view: const {
            &ViewMode {
                kind: BoxViewKind::Grid,
                icon_size: IconSize::Medium,
                show_names: true,
            }
        },
        scroll_offset_dip: 0.0,
        filter_text: "find",
        filter_focused: true,
        filter_placeholder: "Filter...",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    }
}

fn item_view(
    id: u64,
    label: &'static str,
    missing: bool,
    selected: bool,
    hover: f32,
) -> BoxItemView<'static> {
    BoxItemView {
        id: ItemId(id),
        label,
        icon: None,
        is_missing: missing,
        is_selected: selected,
        is_focused: false,
        hover_alpha: hover,
        is_renaming: false,
        is_executable: false,
        is_drop_target: false,
    }
}

fn assert_all_12_token_pairs(tag: &str, r: &DesignTokens) {
    let surf = Color::rgb(r.surface_bg.r, r.surface_bg.g, r.surface_bg.b);
    let card = blend_over(r.card_bg, surf);
    let sel = blend_over(r.selected_bg, surf);
    let hov = blend_over(r.hover_bg, surf);
    let hov_half = blend_over(scale_alpha(r.hover_bg, 0.5), surf);
    for (bg_name, bg) in [
        ("surface", surf),
        ("card", card),
        ("selected", sel),
        ("hover", hov),
        ("hover_0.5", hov_half),
    ] {
        for (fg_name, fg) in [
            ("text_primary", r.text_primary),
            ("text_secondary", r.text_secondary),
            ("warning_fg", r.warning_fg),
        ] {
            let cr = rendered_contrast(fg, bg);
            assert!(cr >= 4.5, "{tag} {fg_name}/{bg_name} cr={cr:.2} < 4.5");
        }
    }
    let acr = contrast_ratio(r.accent, surf);
    assert!(acr >= 3.0, "{tag} accent/surface cr={acr:.2} < 3.0");
}

fn find_text_and_fill(scene: &FrameScene, label: &str, surf: Color) -> (Color, Color) {
    let req = scene
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::DrawText { request } if request.text == label => Some(request),
            _ => None,
        })
        .expect("missing DrawText");
    let pt = Point::new(req.bounds.x + 2.0, req.bounds.y + 2.0);
    let fill = scene
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::FillRoundedRect { rect, color, .. } if rect.contains(pt) => Some(*color),
            _ => None,
        })
        .next_back()
        .map_or(surf, |c| blend_over(c, surf));
    (req.style.color, fill)
}

const SCENE_LABELS: [&str; 9] = [
    "Swatch",
    "ActiveTab",
    "InactiveTab",
    "SelectedItem",
    "HoveredItem",
    "MissingItem",
    "MissingSelected",
    "MissingHovered",
    "Filter...",
];

fn assert_scene_labels_contrast(
    tag: &str,
    box_rgb: Option<u32>,
    base: &DesignTokens,
    hover_a: f32,
) {
    let tabs = [
        BoxTabPillView {
            id: TabId(1),
            label: "ActiveTab",
        },
        BoxTabPillView {
            id: TabId(2),
            label: "InactiveTab",
        },
    ];
    let items = [
        item_view(1, "SelectedItem", false, true, 0.0),
        item_view(2, "HoveredItem", false, false, hover_a),
        item_view(3, "MissingItem", true, false, 0.0),
        item_view(4, "MissingSelected", true, true, 0.0),
        item_view(5, "MissingHovered", true, false, hover_a),
    ];
    let mut input = sample_color_input(box_rgb);
    input.tabs = &tabs;
    input.items = &items;
    input.filter_text = "";
    let mut scene = FrameScene::default();
    build_box_scene(&input, base, LayoutDirection::Ltr, "en-US", &mut scene);
    let surf = box_rgb.filter(|_| !base.high_contrast).map_or_else(
        || Color::rgb(base.surface_bg.r, base.surface_bg.g, base.surface_bg.b),
        |rgb| Color::from_rgb_u32(rgb, 255),
    );
    for label in SCENE_LABELS {
        let (fg, bg) = find_text_and_fill(&scene, label, surf);
        let cr = rendered_contrast(fg, bg);
        assert!(
            cr >= 4.5,
            "{tag} label={label} hover={hover_a} cr={cr:.2} < 4.5"
        );
    }
    build_box_scene(
        &sample_color_input(box_rgb),
        base,
        LayoutDirection::Ltr,
        "en-US",
        &mut scene,
    );
    let (fg, bg) = find_text_and_fill(&scene, "Empty", surf);
    assert!(rendered_contrast(fg, bg) >= 4.5, "{tag} label=Empty < 4.5");
}

#[test]
fn default_themes_and_all_accents_meet_12_pair_and_scene_contrast() {
    for accent_rgb in TEST_ACCENTS {
        let accent = Color::from_rgb_u32(accent_rgb, 255);
        for (name, tokens) in [
            ("dark", DesignTokens::dark(accent, false)),
            ("light", DesignTokens::light(accent, false)),
            ("hc", DesignTokens::high_contrast(accent, false)),
        ] {
            let tag = format!("{name}/acc=0x{accent_rgb:06X}");
            assert_all_12_token_pairs(&tag, &tokens);
            for hover_a in [0.5, 1.0] {
                assert_scene_labels_contrast(&tag, None, &tokens, hover_a);
            }
        }
    }
}

fn hc_snapshot(bg: u32, fg: u32, hi: u32) -> OsVisualSnapshot {
    OsVisualSnapshot {
        high_contrast: true,
        hc_bg_rgb: bg,
        hc_text_rgb: fg,
        hc_highlight_rgb: hi,
        ..OsVisualSnapshot::default()
    }
}

#[test]
fn os_high_contrast_and_center_resolved_tokens_meet_12_pair_and_scene_contrast() {
    let snapshots = [
        (
            "hc_white",
            ThemeMode::System,
            hc_snapshot(0xFFFFFF, 0x000000, 0x37006E),
        ),
        (
            "hc_black",
            ThemeMode::System,
            hc_snapshot(0x000000, 0xFFFFFF, 0x1AEBFF),
        ),
        (
            "hc_desert",
            ThemeMode::System,
            hc_snapshot(0xFFFBF0, 0x3D3D3D, 0x903909),
        ),
        (
            "sys_light_opaque",
            ThemeMode::Light,
            OsVisualSnapshot {
                dark_mode: false,
                transparency_enabled: false,
                ..OsVisualSnapshot::default()
            },
        ),
        ("sys_dark", ThemeMode::Dark, OsVisualSnapshot::default()),
    ];
    for (snap_name, mode, os) in snapshots {
        for accent_rgb in TEST_ACCENTS {
            let app = AppearanceConfig {
                theme_mode: mode,
                use_system_accent: false,
                custom_accent_rgb: accent_rgb,
                ..AppearanceConfig::default()
            };
            let tokens = DesignTokens::resolve(&app, &os, "Windows 11 26300", false);
            let tag = format!("{snap_name}/acc=0x{accent_rgb:06X}");
            assert_all_12_token_pairs(&tag, &tokens);
            if tokens.high_contrast {
                let surf = Color::rgb(
                    tokens.surface_bg.r,
                    tokens.surface_bg.g,
                    tokens.surface_bg.b,
                );
                assert!(
                    contrast_ratio(tokens.accent, surf) >= 4.5,
                    "{tag} hc accent < 4.5"
                );
            }
            for hover_a in [0.5, 1.0] {
                assert_scene_labels_contrast(&tag, None, &tokens, hover_a);
            }
        }
    }
}

#[test]
fn custom_box_color_swatches_256_grayscale_and_16_cube_pass_12_pairs() {
    let targeted = [
        0x1E293B, 0x0F3D5E, 0x2B2F3A, 0xF1F5F9, 0x757575, 0x767676, 0x777777, 0x787878, 0x808080,
        0x858585, 0x909090, 0x555555, 0x606060, 0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0x00FFFF,
        0xFF00FF, 0x7F0000, 0x007F00, 0x00007F, 0xFF8080, 0x80FF80, 0x8080FF, 0xF59E0B, 0xFFFFFF,
        0x0044DD, 0x0022FF, 0x0033EE, 0x00E9DF,
    ];
    let accent = Color::rgb(0x00, 0x78, 0xD4);
    for (name, base) in [
        ("light", DesignTokens::light(accent, false)),
        ("dark", DesignTokens::dark(accent, false)),
    ] {
        for rgb in targeted {
            let r = resolve_box_tokens(&sample_color_input(Some(rgb)), &base);
            assert_all_12_token_pairs(&format!("{name}/0x{rgb:06X}"), &r);
        }
        for v in 0u32..=255 {
            let rgb = (v << 16) | (v << 8) | v;
            let r = resolve_box_tokens(&sample_color_input(Some(rgb)), &base);
            assert_all_12_token_pairs(&format!("{name}/gray=0x{rgb:06X}"), &r);
        }
        for ri in 0u32..16 {
            for gi in 0u32..16 {
                for bi in 0u32..16 {
                    let rgb = ((ri * 17) << 16) | ((gi * 17) << 8) | (bi * 17);
                    let r = resolve_box_tokens(&sample_color_input(Some(rgb)), &base);
                    assert_all_12_token_pairs(&format!("{name}/cube=0x{rgb:06X}"), &r);
                }
            }
        }
    }
}

#[test]
fn build_box_scene_targeted_rgbs_meet_rendered_contrast() {
    let targeted = [
        0x1E293B, 0x0F3D5E, 0x2B2F3A, 0xF1F5F9, 0x757575, 0x787878, 0x808080, 0x858585, 0x909090,
        0x555555, 0x606060, 0xFF0000, 0x0000FF, 0x0044DD, 0x0022FF, 0x0033EE, 0x00E9DF, 0xF59E0B,
        0xFFFFFF,
    ];
    let accent = Color::rgb(0x00, 0x78, 0xD4);
    for (name, base) in [
        ("light", DesignTokens::light(accent, false)),
        ("dark", DesignTokens::dark(accent, false)),
    ] {
        for rgb in targeted {
            for hover_a in [0.5, 1.0] {
                assert_scene_labels_contrast(
                    &format!("{name}/0x{rgb:06X}"),
                    Some(rgb),
                    &base,
                    hover_a,
                );
            }
        }
    }
}
