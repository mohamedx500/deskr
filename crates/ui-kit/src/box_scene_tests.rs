use deskr_core::{BoxId, BoxViewKind, IconSize, ItemId, TabId, TitleVisibility, ViewMode};

use super::*;
use crate::box_hit::{BoxHitTarget, ResizeEdgeKind};
use crate::tokens::{Color, DesignTokens};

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
        tabs: &tabs,
        active_tab: TabId(1),
        tab_switch_progress: 1.0,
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
                tabs: &tabs,
                active_tab: TabId(1),
                tab_switch_progress: 1.0,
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
