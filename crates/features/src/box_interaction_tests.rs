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
    // Sub-threshold jitter keeps double-click safe.
    assert_eq!(
        st.on_pointer_move(BoxId(1), 21.0, 12.0, Some(Point::new(121.0, 92.0)), &hit),
        BoxInteractionAction::None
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
        BoxInteractionAction::None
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
