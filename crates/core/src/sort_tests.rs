use super::*;
use crate::items::{ItemAvailability, ItemMetadata};
use crate::model::IconSourceKey;
use crate::tabs::{TabSource, ViewMode};

fn item_with(
    id: u64,
    name: &str,
    manual_order: u32,
    kind: ItemKind,
    meta: ItemMetadata,
) -> ItemRef {
    ItemRef {
        id: ItemId(id),
        source: IconSourceKey::Path(format!(r"C:\Desktop\{name}")),
        path: format!(r"C:\Desktop\{name}"),
        display_name: name.to_owned(),
        kind,
        availability: ItemAvailability::Available,
        metadata: meta,
        manual_order,
    }
}

#[test]
fn natural_ci_orders_numbers_unicode_and_tiebreaks_cleanly() {
    let mut names = [
        "file10.txt",
        "File2.txt",
        "file1.txt",
        "file02.txt",
        "file2.txt",
        "ملف2",
        "ملف10",
    ];
    names.sort_by(|a, b| cmp_name_natural_ci(a, b));
    assert_eq!(
        names,
        [
            "file1.txt",
            "File2.txt",
            "file02.txt",
            "file2.txt",
            "file10.txt",
            "ملف2",
            "ملف10"
        ]
    );
}

fn sample_sort_items() -> BTreeMap<ItemId, ItemRef> {
    let mut map = BTreeMap::new();
    let i1 = item_with(
        1,
        "item2.png",
        2,
        ItemKind::File,
        ItemMetadata {
            size_bytes: 500,
            item_type: "png".into(),
            created_epoch_secs: 30,
            modified_epoch_secs: 200,
            added_epoch_secs: 1000,
            usage_count: 5,
        },
    );
    let i2 = item_with(
        2,
        "item10.txt",
        0,
        ItemKind::File,
        ItemMetadata {
            size_bytes: 100,
            item_type: String::new(),
            created_epoch_secs: 10,
            modified_epoch_secs: 300,
            added_epoch_secs: 500,
            usage_count: 20,
        },
    );
    let i3 = item_with(
        3,
        "FolderA",
        1,
        ItemKind::Directory,
        ItemMetadata {
            size_bytes: 0,
            item_type: String::new(),
            created_epoch_secs: 20,
            modified_epoch_secs: 100,
            added_epoch_secs: 750,
            usage_count: 1,
        },
    );
    map.insert(i1.id, i1);
    map.insert(i2.id, i2);
    map.insert(i3.id, i3);
    map
}

#[test]
fn all_nine_sort_modes_order_deterministically() {
    let map = sample_sort_items();
    let cases = [
        (SortMode::None, false, vec![ItemId(2), ItemId(3), ItemId(1)]),
        (
            SortMode::ReverseOrder,
            false,
            vec![ItemId(1), ItemId(3), ItemId(2)],
        ),
        (
            SortMode::ReverseOrder,
            true,
            vec![ItemId(2), ItemId(3), ItemId(1)],
        ),
        (SortMode::Name, false, vec![ItemId(3), ItemId(1), ItemId(2)]),
        (SortMode::Name, true, vec![ItemId(2), ItemId(1), ItemId(3)]),
        (SortMode::Size, false, vec![ItemId(3), ItemId(2), ItemId(1)]),
        (
            SortMode::ItemType,
            false,
            vec![ItemId(3), ItemId(1), ItemId(2)],
        ),
        (
            SortMode::DateCreated,
            false,
            vec![ItemId(2), ItemId(3), ItemId(1)],
        ),
        (
            SortMode::DateModified,
            false,
            vec![ItemId(3), ItemId(1), ItemId(2)],
        ),
        (
            SortMode::DateAdded,
            false,
            vec![ItemId(2), ItemId(3), ItemId(1)],
        ),
        (
            SortMode::UsageFrequency,
            true,
            vec![ItemId(2), ItemId(1), ItemId(3)],
        ),
    ];

    for (mode, descending, expected) in cases {
        let tab = DesktopTab {
            id: crate::model::TabId(1),
            name: "Test".into(),
            source: TabSource::Manual,
            sort: TabSort { mode, descending },
            view: ViewMode::default(),
            item_ids: vec![ItemId(1), ItemId(2), ItemId(3)],
        };
        let mut out = Vec::new();
        sorted_tab_items(&tab, &map, &mut out);
        assert_eq!(out, expected, "failed for {mode:?} desc={descending}");
    }
}
