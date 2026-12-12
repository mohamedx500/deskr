use deskr_core::{BoxId, BoxViewKind, IconSize, ItemId, TabId, TitleVisibility, ViewMode};

use super::*;
use crate::box_hit::{BoxHitTarget, ResizeEdgeKind};
use crate::scene::BitmapId;
use crate::tokens::{Color, DesignTokens};

fn sample_box_input<'a>(
    title: &'a str,
    tabs: &'a [BoxTabPillView<'a>],
    items: &'a [BoxItemView<'a>],
    view: &'a ViewMode,
) -> BoxSceneInput<'a> {
    BoxSceneInput {
        box_id: BoxId(1),
        title,
        width: 320.0,
        height: 240.0,
        animated_height: 240.0,
        surface_opacity: 0.9,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: false,
        box_color_rgb: None,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items,
        view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    }
}

fn six_sample_tabs() -> [BoxTabPillView<'static>; 6] {
    [
        BoxTabPillView {
            id: TabId(1),
            label: "Main",
        },
        BoxTabPillView {
            id: TabId(2),
            label: "Work",
        },
        BoxTabPillView {
            id: TabId(3),
            label: "Media",
        },
        BoxTabPillView {
            id: TabId(4),
            label: "Archive",
        },
        BoxTabPillView {
            id: TabId(5),
            label: "Scratch",
        },
        BoxTabPillView {
            id: TabId(6),
            label: "Tab 6",
        },
    ]
}

fn sample_items(count: usize) -> Vec<BoxItemView<'static>> {
    (0..count)
        .map(|i| BoxItemView {
            id: ItemId((i + 1) as u64),
            label: "Item",
            icon: None,
            is_missing: false,
            is_selected: false,
            is_focused: false,
            hover_alpha: 0.0,
            is_renaming: false,
            is_executable: false,
            is_drop_target: false,
        })
        .collect()
}

#[test]
fn rtl_content_rect_clears_scrollbar_and_emits_left_resize_edge() {
    let items = sample_items(30);
    let tabs = [BoxTabPillView {
        id: TabId(1),
        label: "Main",
    }];
    let view = ViewMode {
        kind: BoxViewKind::Grid,
        icon_size: IconSize::Medium,
        show_names: true,
    };
    let input = BoxSceneInput {
        box_id: BoxId(1),
        title: "RTL",
        width: 320.0,
        height: 220.0,
        animated_height: 220.0,
        surface_opacity: 0.85,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: true,
        box_color_rgb: None,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs: &tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items: &items,
        view: &view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    };
    let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), true);
    let mut scene = FrameScene::default();
    let hit = build_box_scene(&input, &tokens, LayoutDirection::Rtl, "ar", &mut scene);

    assert!(hit.content_rect().x >= 14.0);
    assert_eq!(hit.hit_test(6.0, 110.0), BoxHitTarget::ScrollbarTrack);
    assert_eq!(
        hit.hit_test(2.0, 110.0),
        BoxHitTarget::ResizeEdge(ResizeEdgeKind::Left)
    );
    assert_eq!(
        hit.hit_test(4.0, 216.0),
        BoxHitTarget::ResizeEdge(ResizeEdgeKind::BottomCorner)
    );
}

#[test]
fn box_content_rect_matches_build_box_scene_across_title_modes_and_filter() {
    let items = sample_items(2);
    let tabs = [BoxTabPillView {
        id: TabId(1),
        label: "Main",
    }];
    let view = ViewMode::default();
    let tokens = DesignTokens::light(Color::rgb(0x00, 0x78, 0xD4), false);
    for vis in [
        TitleVisibility::Always,
        TitleVisibility::Never,
        TitleVisibility::Mouseover,
        TitleVisibility::InTabMode,
    ] {
        for filter_focused in [false, true] {
            let input = BoxSceneInput {
                box_id: BoxId(1),
                title: "Test",
                width: 320.0,
                height: 240.0,
                animated_height: 240.0,
                surface_opacity: 0.9,
                rolled_up: false,
                frozen: false,
                title_visibility: vis,
                pointer_inside: false,
                box_color_rgb: None,
                title_font_family: None,
                title_font_size_dip: None,
                backdrop: None,
                tabs: &tabs,
                active_tab: TabId(1),
                tab_switch_progress: 1.0,
                tab_renaming: false,
                items: &items,
                view: &view,
                scroll_offset_dip: 0.0,
                filter_text: "",
                filter_focused,
                filter_placeholder: "Filter...",
                empty_hint: "Empty",
                rubber_band: None,
                drag_over_box: false,
            };
            let mut scene = FrameScene::default();
            let hit = build_box_scene(&input, &tokens, LayoutDirection::Ltr, "en-US", &mut scene);
            let helper = box_content_rect(
                320.0,
                240.0,
                vis,
                false,
                false,
                tabs.len(),
                filter_focused,
                LayoutDirection::Ltr,
            );
            assert_eq!(hit.content_rect(), helper);
        }
    }
}

#[test]
fn custom_box_color_enforces_contrast_and_large_title_font_expands_header() {
    let items = sample_items(1);
    let tabs = [BoxTabPillView {
        id: TabId(1),
        label: "Main",
    }];
    let view = ViewMode::default();
    let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), false);
    let input = BoxSceneInput {
        box_id: BoxId(1),
        title: "Large Custom",
        width: 320.0,
        height: 240.0,
        animated_height: 240.0,
        surface_opacity: 0.85,
        rolled_up: false,
        frozen: false,
        title_visibility: TitleVisibility::Always,
        pointer_inside: false,
        box_color_rgb: Some(0xF8FAFC),
        title_font_family: Some("Cascadia Code"),
        title_font_size_dip: Some(28.0),
        backdrop: Some(BoxBackdropView {
            bitmap: BitmapId(42),
            src: Some(Rect::new(10.0, 20.0, 160.0, 120.0)),
        }),
        tabs: &tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items: &items,
        view: &view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    };
    let mut scene = FrameScene::default();
    let hit = build_box_scene(&input, &tokens, LayoutDirection::Ltr, "en-US", &mut scene);
    assert_custom_title_and_backdrop(&scene, &hit);
}

fn assert_custom_title_and_backdrop(scene: &FrameScene, hit: &BoxHitMap) {
    assert!(matches!(
        scene.ops.get(1),
        Some(DrawOp::FillRoundedBitmap {
            bitmap: BitmapId(42),
            ..
        })
    ));
    let title_draw = scene.ops.iter().find_map(|op| match op {
        DrawOp::DrawText { request } if request.text == "Large Custom" => Some(request),
        _ => None,
    });
    let req = title_draw.expect("title text draw op");
    assert_eq!(req.style.font_family, "Cascadia Code");
    assert!((req.style.font_size - 28.0).abs() < 0.01);
    assert!(req.bounds.height >= 36.0);
    assert!(
        crate::tokens_resolve::contrast_ratio(req.style.color, Color::from_rgb_u32(0xF8FAFC, 255))
            >= 4.5
    );
    assert!(hit.content_rect().y > BOX_HEADER_HEIGHT_DIP + BOX_TAB_STRIP_HEIGHT_DIP);
}

#[test]
fn tab_strip_places_add_button_next_to_tabs_in_ltr_rtl_and_overflow() {
    let tabs = six_sample_tabs();
    let view = ViewMode::default();
    for (dir, locale) in [
        (LayoutDirection::Ltr, "en-US"),
        (LayoutDirection::Rtl, "ar"),
    ] {
        let mut input = sample_box_input("Box", &tabs, &[], &view);
        input.width = 300.0;
        input.height = 220.0;
        input.animated_height = 220.0;
        input.pointer_inside = true;
        input.active_tab = TabId(6);
        input.tab_renaming = true;
        let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), dir == LayoutDirection::Rtl);
        let mut scene = FrameScene::default();
        let hit = build_box_scene(&input, &tokens, dir, locale, &mut scene);
        // Both active tab 6 and the `+` button must be hit-testable even on a narrow 300px box.
        assert!(
            hit.entries
                .iter()
                .any(|e| e.target == BoxHitTarget::TabPill(TabId(6)))
        );
        assert!(
            hit.entries
                .iter()
                .any(|e| e.target == BoxHitTarget::AddTabButton)
        );
    }
}
