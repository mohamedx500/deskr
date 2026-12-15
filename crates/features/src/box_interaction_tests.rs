use deskr_core::{BoxId, BoxViewKind, IconSize, TabId, TitleVisibility, ViewMode};
use deskr_ui_kit::{
    BoxSceneInput, BoxTabPillView, Color, DesignTokens, FrameScene, LayoutDirection,
    build_box_scene,
};

use super::*;

fn sample_hit_map(rtl: bool, frozen: bool, rolled_up: bool) -> BoxHitMap {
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
        title: "Box",
        width: 320.0,
        height: 240.0,
        animated_height: if rolled_up { 36.0 } else { 240.0 },
        surface_opacity: 0.9,
        rolled_up,
        frozen,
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
        items: &[],
        view: &view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter...",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    };
    let dir = if rtl {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    };
    let tokens = DesignTokens::dark(Color::rgb(0x00, 0x78, 0xD4), rtl);
    let mut scene = FrameScene::default();
    build_box_scene(&input, &tokens, dir, "en-US", &mut scene)
}

fn drag_ctx(
    cursor_x: f32,
    cursor_y: f32,
    frozen: bool,
    rolled_up: bool,
    rtl: bool,
) -> BoxDragContext {
    BoxDragContext {
        rect_dip: RectDip::new(100.0, 80.0, 320.0, 240.0),
        cursor_mon_dip: Point::new(cursor_x, cursor_y),
        frozen,
        rolled_up,
        rtl,
        min_width_dip: 160.0,
        min_height_dip: 120.0,
    }
}

#[test]
fn title_bar_drag_moves_box_and_releases_cleanly() {
    let hit = sample_hit_map(false, false, false);
    let mut st = BoxInteractionState::default();
    let act0 = st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        20.0,
        12.0,
        KeyModifiers::default(),
        &hit,
        &[],
        Some(drag_ctx(120.0, 92.0, false, false, false)),
    );
    assert_eq!(act0, BoxInteractionAction::None);
    assert!(st.is_dragging_box());
    // True 1:1 tracking: intentional 1 DIP nudge moves immediately with zero sticky deadzone.
    assert_eq!(
        st.on_pointer_move(BoxId(1), 21.0, 12.0, Some(Point::new(121.0, 92.0)), &hit),
        BoxInteractionAction::MoveBox {
            box_id: BoxId(1),
            new_origin: (101.0, 80.0),
        }
    );
    let moved = st.on_pointer_move(BoxId(1), 50.0, 30.0, Some(Point::new(160.0, 122.0)), &hit);
    assert_eq!(
        moved,
        BoxInteractionAction::MoveBox {
            box_id: BoxId(1),
            new_origin: (140.0, 110.0),
        }
    );
    assert_eq!(
        st.on_mouse_up(MouseButton::Left),
        BoxInteractionAction::FinishBoxDrag {
            box_id: BoxId(1),
            final_rect: RectDip::new(140.0, 110.0, 320.0, 240.0),
            is_move: true,
        }
    );
    assert!(!st.is_dragging_box());
}

#[test]
fn resize_edges_work_in_ltr_and_rtl() {
    let hit_ltr = sample_hit_map(false, false, false);
    let mut st = BoxInteractionState::default();
    st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        318.0,
        238.0,
        KeyModifiers::default(),
        &hit_ltr,
        &[],
        Some(drag_ctx(418.0, 318.0, false, false, false)),
    );
    assert_eq!(
        st.on_pointer_move(
            BoxId(1),
            348.0,
            278.0,
            Some(Point::new(448.0, 358.0)),
            &hit_ltr
        ),
        BoxInteractionAction::ResizeBox {
            box_id: BoxId(1),
            new_rect: RectDip::new(100.0, 80.0, 350.0, 280.0),
        }
    );
    st.cancel_active_drag();

    let hit_rtl = sample_hit_map(true, false, false);
    st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        2.0,
        120.0,
        KeyModifiers::default(),
        &hit_rtl,
        &[],
        Some(drag_ctx(102.0, 200.0, false, false, true)),
    );
    assert_eq!(
        st.on_pointer_move(
            BoxId(1),
            -28.0,
            120.0,
            Some(Point::new(72.0, 200.0)),
            &hit_rtl
        ),
        BoxInteractionAction::ResizeBox {
            box_id: BoxId(1),
            new_rect: RectDip::new(70.0, 80.0, 350.0, 240.0),
        }
    );
}

#[test]
fn frozen_or_rolled_up_box_ignores_drag_and_resize() {
    let hit_ltr = sample_hit_map(false, false, false);
    let mut st = BoxInteractionState::default();
    st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        20.0,
        12.0,
        KeyModifiers::default(),
        &hit_ltr,
        &[],
        Some(drag_ctx(120.0, 92.0, true, false, false)),
    );
    assert!(!st.is_dragging_box());
    st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        318.0,
        238.0,
        KeyModifiers::default(),
        &hit_ltr,
        &[],
        Some(drag_ctx(418.0, 318.0, false, true, false)),
    );
    assert!(!st.is_dragging_box());
}

#[test]
fn menu_button_defers_open_box_menu_until_mouse_up() {
    let hit_ltr = sample_hit_map(false, false, false);
    let mut st = BoxInteractionState::default();
    let down = st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        302.0,
        18.0,
        KeyModifiers::default(),
        &hit_ltr,
        &[],
        Some(drag_ctx(402.0, 98.0, false, false, false)),
    );
    assert_eq!(down, BoxInteractionAction::None);
    assert_eq!(
        st.on_mouse_up(MouseButton::Left),
        BoxInteractionAction::OpenBoxMenu {
            box_id: BoxId(1),
            anchor_dip: Some((302.0, 18.0)),
            items: Vec::new(),
        }
    );
}

pub(super) fn build_item_hitmap(count: u64) -> deskr_ui_kit::BoxHitMap {
    let items: Vec<_> = (0..count)
        .map(|i| deskr_ui_kit::BoxItemView {
            id: ItemId(i + 1),
            label: "item.txt",
            icon: None,
            is_missing: false,
            is_selected: false,
            is_focused: false,
            hover_alpha: 0.0,
            is_renaming: false,
            is_executable: false,
            is_drop_target: false,
        })
        .collect();
    let tabs = [deskr_ui_kit::BoxTabPillView {
        id: deskr_core::TabId(1),
        label: "Main",
    }];
    let view = deskr_core::ViewMode::default();
    let input = deskr_ui_kit::BoxSceneInput {
        box_id: BoxId(1),
        title: "Long List",
        width: 320.0,
        height: 240.0,
        animated_height: 240.0,
        surface_opacity: 0.9,
        rolled_up: false,
        frozen: false,
        title_visibility: deskr_core::TitleVisibility::Always,
        pointer_inside: true,
        box_color_rgb: None,
        title_font_family: None,
        title_font_size_dip: None,
        backdrop: None,
        tabs: &tabs,
        active_tab: deskr_core::TabId(1),
        tab_switch_progress: 1.0,
        tab_renaming: false,
        items: &items,
        view: &view,
        scroll_offset_dip: 0.0,
        filter_text: "",
        filter_focused: false,
        filter_placeholder: "Filter",
        empty_hint: "Empty",
        rubber_band: None,
        drag_over_box: false,
    };
    let tokens =
        deskr_ui_kit::DesignTokens::dark(deskr_ui_kit::Color::rgb(0x00, 0x78, 0xD4), false);
    let mut scene = deskr_ui_kit::FrameScene::default();
    deskr_ui_kit::build_box_scene(
        &input,
        &tokens,
        deskr_ui_kit::LayoutDirection::Ltr,
        "en",
        &mut scene,
    )
}

#[test]
fn long_icon_list_scrolls_past_2000_dips_via_wheel_and_scrollbar_drag() {
    let hm = build_item_hitmap(500);
    assert!(hm.max_scroll_dip() > 8_000.0);

    let mut st = BoxInteractionState::default();
    for _ in 0..400 {
        let _ = st.on_wheel(-120.0, hm.max_scroll_dip());
    }
    assert!((st.scroll_offset_dip - hm.max_scroll_dip()).abs() < 0.5);

    let track = hm.scrollbar_track().expect("scrollbar track");
    let _ = st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        track.x + 2.0,
        track.y + 2.0,
        KeyModifiers::default(),
        &hm,
        &[],
        None,
    );
    assert!(st.scroll_offset_dip < 50.0);
    let _ = st.on_pointer_move(BoxId(1), track.x + 2.0, track.bottom() - 2.0, None, &hm);
    assert!((st.scroll_offset_dip - hm.max_scroll_dip()).abs() < 1.0);
    let _ = st.on_mouse_up(MouseButton::Left);
}
