use deskr_core::{IconSourceKey, ItemAvailability, ItemKind, ItemMetadata, TabId};

use super::*;

fn arena(ids: &[u64]) -> BTreeMap<ItemId, ItemRef> {
    ids.iter()
        .map(|&n| {
            let id = ItemId(n);
            (
                id,
                ItemRef {
                    id,
                    source: IconSourceKey::Path(format!("c:/{n}")),
                    path: format!("C:\\{n}"),
                    display_name: format!("item_{n}"),
                    kind: ItemKind::File,
                    availability: ItemAvailability::Available,
                    metadata: ItemMetadata::default(),
                    manual_order: n as u32,
                },
            )
        })
        .collect()
}

#[test]
fn rtl_keyboard_nav_and_f2_rename_work() {
    let mut st = BoxInteractionState::default();
    let ids = [ItemId(1), ItemId(2), ItemId(3)];
    let items = arena(&[1, 2, 3]);
    st.focused = Some(ItemId(1));

    // In RTL, ArrowLeft advances toward index 1.
    st.on_key_down(
        BoxId(1),
        VirtualKey::Left,
        KeyModifiers::default(),
        &ids,
        &items,
        3,
        true,
    );
    assert_eq!(st.focused, Some(ItemId(2)));

    // F2 enters inline rename, Enter commits.
    st.on_key_down(
        BoxId(1),
        VirtualKey::F2,
        KeyModifiers::default(),
        &ids,
        &items,
        3,
        true,
    );
    assert!(st.rename.is_some());
    st.on_char('_');
    st.on_char('x');
    let act = st.on_key_down(
        BoxId(1),
        VirtualKey::Enter,
        KeyModifiers::default(),
        &ids,
        &items,
        3,
        true,
    );
    assert_eq!(
        act,
        BoxInteractionAction::CommitRename {
            item_id: ItemId(2),
            new_name: "item_2_x".into(),
        }
    );
}

#[test]
fn control_chars_are_ignored_in_on_char() {
    let mut st = BoxInteractionState::default();
    st.begin_rename(ItemId(1), "alpha");
    for ch in ['\r', '\x08', '\x1b'] {
        assert_eq!(st.on_char(ch), BoxInteractionAction::None);
    }
    assert_eq!(st.rename.as_ref().map(|r| r.buffer.as_str()), Some("alpha"));

    st.rename = None;
    st.focus_filter();
    assert_eq!(st.on_char('a'), BoxInteractionAction::Redraw);
    for ch in ['\r', '\x08', '\x1b'] {
        assert_eq!(st.on_char(ch), BoxInteractionAction::None);
    }
    assert_eq!(st.filter.query(), "a");
}

#[test]
fn tab_inline_rename_replaces_default_label_and_commits_on_enter() {
    let mut st = BoxInteractionState::default();
    st.begin_tab_rename(TabId(2), "Tab 2", true);
    assert!(st.holds_open());
    st.on_char('W');
    st.on_char('o');
    st.on_char('r');
    st.on_char('k');
    let act = st.on_key_down(
        BoxId(1),
        VirtualKey::Enter,
        KeyModifiers::default(),
        &[],
        &BTreeMap::new(),
        1,
        false,
    );
    assert_eq!(
        act,
        BoxInteractionAction::CommitTabRename {
            tab_id: TabId(2),
            new_name: "Work".into(),
        }
    );
    assert!(st.tab_rename.is_none());
}
