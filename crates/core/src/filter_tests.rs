use super::*;
use crate::items::{ItemAvailability, ItemMetadata};
use crate::model::{IconSourceKey, SortMode, TabId, TabSort};
use crate::tabs::{TabSource, ViewMode};

fn make_item(id: u64, name: &str, path: &str, kind: ItemKind, item_type: &str) -> ItemRef {
    ItemRef {
        id: ItemId(id),
        source: IconSourceKey::Path(path.to_owned()),
        path: path.to_owned(),
        display_name: name.to_owned(),
        kind,
        availability: ItemAvailability::Available,
        metadata: ItemMetadata {
            item_type: item_type.to_owned(),
            ..ItemMetadata::default()
        },
        manual_order: id as u32,
    }
}

fn sample_tab_and_items() -> (DesktopTab, BTreeMap<ItemId, ItemRef>) {
    let mut items = BTreeMap::new();
    items.insert(
        ItemId(1),
        make_item(
            1,
            "Quarterly Report.pdf",
            r"C:\Users\demo\Desktop\Quarterly Report.pdf",
            ItemKind::File,
            "PDF Document",
        ),
    );
    items.insert(
        ItemId(2),
        make_item(
            2,
            "مشروع_صور",
            r"C:\Users\demo\Desktop\مشروع_صور",
            ItemKind::Directory,
            "",
        ),
    );
    items.insert(
        ItemId(3),
        make_item(
            3,
            "Vacation.PNG",
            r"C:\Users\demo\Pictures\Vacation.PNG",
            ItemKind::File,
            "",
        ),
    );
    let tab = DesktopTab {
        id: TabId(1),
        name: "All".into(),
        source: TabSource::Manual,
        sort: TabSort {
            mode: SortMode::Name,
            descending: false,
        },
        view: ViewMode::default(),
        item_ids: vec![ItemId(1), ItemId(2), ItemId(3)],
    };
    (tab, items)
}

#[test]
fn instant_filter_matches_tokens_extensions_kinds_and_unicode() {
    let (tab, items) = sample_tab_and_items();

    let mut filter = InstantFilter::new();
    let mut out = Vec::with_capacity(8);

    filter.set_query("   ");
    assert!(filter.is_empty());
    filter.filter_tab_into(&tab, &items, &mut out);
    assert_eq!(out, vec![ItemId(1), ItemId(3), ItemId(2)]);

    filter.set_query("REPORT .pdf");
    assert_eq!(filter.query(), "REPORT .pdf");
    filter.filter_tab_into(&tab, &items, &mut out);
    assert_eq!(out, vec![ItemId(1)]);

    filter.set_query("folder صور");
    filter.filter_tab_into(&tab, &items, &mut out);
    assert_eq!(out, vec![ItemId(2)]);

    filter.set_query("pictures png");
    filter.filter_tab_into(&tab, &items, &mut out);
    assert_eq!(out, vec![ItemId(3)]);
}
