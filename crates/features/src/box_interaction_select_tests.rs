use std::collections::BTreeMap;

use deskr_core::{BoxId, ItemId};

use super::tests::build_item_hitmap;
use super::*;

fn tile_rect(hm: &BoxHitMap, target: ItemId) -> deskr_ui_kit::Rect {
    hm.item_rects()
        .iter()
        .find(|&&(id, _)| id == target)
        .expect("tile rect")
        .1
}

fn tile_center(hm: &BoxHitMap, target: ItemId) -> Point {
    let r = tile_rect(hm, target);
    Point::new(r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn ldown(
    st: &mut BoxInteractionState,
    p: Point,
    mods: KeyModifiers,
    hm: &BoxHitMap,
    ordered: &[ItemId],
) -> BoxInteractionAction {
    st.on_mouse_down(
        BoxId(1),
        MouseButton::Left,
        p.x,
        p.y,
        mods,
        hm,
        ordered,
        None,
    )
}

#[test]
fn ctrl_click_multi_select_preserved_on_mousedown_and_collapses_only_on_click_up() {
    let hm = build_item_hitmap(5);
    let ordered: Vec<ItemId> = (1..=5).map(ItemId).collect();
    let ctrl = KeyModifiers {
        ctrl: true,
        shift: false,
        alt: false,
    };
    let none = KeyModifiers::default();

    let mut st = BoxInteractionState::default();
    for id in [ItemId(1), ItemId(3), ItemId(5)] {
        let _ = ldown(&mut st, tile_center(&hm, id), ctrl, &hm, &ordered);
        let _ = st.on_mouse_up(MouseButton::Left);
    }
    assert_eq!(st.selected.len(), 3);

    // Pressing down on already-selected item without modifiers keeps all 3 for drag initiation.
    let p3 = tile_center(&hm, ItemId(3));
    let _ = ldown(&mut st, p3, none, &hm, &ordered);
    assert_eq!(st.selected.len(), 3);
    assert_eq!(
        st.on_pointer_move(BoxId(1), p3.x + 12.0, p3.y + 12.0, None, &hm),
        BoxInteractionAction::StartOutboundDrag {
            box_id: BoxId(1),
            items: vec![ItemId(1), ItemId(3), ItemId(5)],
        }
    );

    // Clicking WITHOUT dragging collapses to that single item on mouse-up.
    let _ = ldown(&mut st, p3, none, &hm, &ordered);
    assert_eq!(st.selected.len(), 3);
    assert_eq!(
        st.on_mouse_up(MouseButton::Left),
        BoxInteractionAction::Redraw
    );
    assert_eq!(
        st.selected.iter().copied().collect::<Vec<_>>(),
        vec![ItemId(3)]
    );
}

#[test]
fn shift_click_and_ctrl_a_feed_all_selected_items_into_drag() {
    let hm = build_item_hitmap(5);
    let ordered: Vec<ItemId> = (1..=5).map(ItemId).collect();
    let ctrl = KeyModifiers {
        ctrl: true,
        shift: false,
        alt: false,
    };
    let shift = KeyModifiers {
        ctrl: false,
        shift: true,
        alt: false,
    };
    let none = KeyModifiers::default();
    let mut st = BoxInteractionState::default();

    let _ = ldown(&mut st, tile_center(&hm, ItemId(3)), none, &hm, &ordered);
    let _ = st.on_mouse_up(MouseButton::Left);
    let _ = ldown(&mut st, tile_center(&hm, ItemId(1)), shift, &hm, &ordered);
    let _ = st.on_mouse_up(MouseButton::Left);
    assert_eq!(st.selected.len(), 3);

    let _ = st.on_key_down(
        BoxId(1),
        deskr_platform::VirtualKey::Other(u16::from(b'A')),
        ctrl,
        &ordered,
        &BTreeMap::new(),
        4,
        false,
    );
    assert_eq!(st.selected.len(), 5);
    let p2 = tile_center(&hm, ItemId(2));
    let _ = ldown(&mut st, p2, none, &hm, &ordered);
    assert_eq!(
        st.on_pointer_move(BoxId(1), p2.x + 10.0, p2.y, None, &hm),
        BoxInteractionAction::StartOutboundDrag {
            box_id: BoxId(1),
            items: ordered,
        }
    );
}

#[test]
fn marquee_rubber_band_feeds_all_selected_items_into_drag() {
    let hm = build_item_hitmap(3);
    let ordered: Vec<ItemId> = (1..=3).map(ItemId).collect();
    let none = KeyModifiers::default();
    let mut st = BoxInteractionState::default();

    let r1 = tile_rect(&hm, ItemId(1));
    let r2 = tile_rect(&hm, ItemId(2));
    // Start rubber-band in genuine empty body area below row 1 and sweep over tiles 1 & 2.
    let start = Point::new(r2.x + r2.width * 0.5, r2.bottom() + 24.0);
    assert_eq!(hm.hit_test(start.x, start.y), BoxHitTarget::EmptyContent);
    let _ = ldown(&mut st, start, none, &hm, &ordered);
    let _ = st.on_pointer_move(BoxId(1), r1.x + 4.0, r1.y + 4.0, None, &hm);
    let _ = st.on_mouse_up(MouseButton::Left);
    assert!(st.selected.contains(&ItemId(1)) && st.selected.contains(&ItemId(2)));

    let expected: Vec<ItemId> = st.selected.iter().copied().collect();
    let p1 = tile_center(&hm, ItemId(1));
    let _ = ldown(&mut st, p1, none, &hm, &ordered);
    assert_eq!(
        st.on_pointer_move(BoxId(1), p1.x + 12.0, p1.y, None, &hm),
        BoxInteractionAction::StartOutboundDrag {
            box_id: BoxId(1),
            items: expected,
        }
    );
}
