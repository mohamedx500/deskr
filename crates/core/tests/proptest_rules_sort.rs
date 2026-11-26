//! Property-based tests for sorting total orders, instant filtering, rule algebra, and routing invariants.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use deskr_core::{
    BoxPlacement, DesktopDocument, IconSourceKey, InstantFilter, ItemAvailability, ItemCategory,
    ItemId, ItemKind, ItemMetadata, ItemObservation, ItemRef, RectDip, RuleEvalContext, RuleExpr,
    SortMode, TabId, TabSort, TabSource, ViewMode, cmp_name_natural_ci, compare_items,
    evaluate_rule, sort_item_ids_in_place, sorted_tab_items,
};
use proptest::prelude::*;

fn placement() -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 16.0,
            y: 16.0,
            width: 320.0,
            height: 240.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

fn sort_mode_strategy() -> impl Strategy<Value = SortMode> {
    prop_oneof![
        Just(SortMode::None),
        Just(SortMode::Name),
        Just(SortMode::Size),
        Just(SortMode::ItemType),
        Just(SortMode::DateCreated),
        Just(SortMode::DateModified),
        Just(SortMode::DateAdded),
        Just(SortMode::UsageFrequency),
        Just(SortMode::ReverseOrder),
    ]
}

fn item_strategy(id: u64) -> impl Strategy<Value = ItemRef> {
    (
        "[A-Za-z0-9_\\.]{1,12}",
        0u64..100_000,
        0u64..1_000_000,
        0u64..1_000_000,
        0u64..1_000_000,
        0u32..500,
        0u32..100,
        prop_oneof![Just("png"), Just("mp4"), Just("txt"), Just("")],
    )
        .prop_map(move |(name, size, cr, mo, ad, usage, order, ext)| {
            let full = if ext.is_empty() {
                name.clone()
            } else {
                format!("{name}.{ext}")
            };
            ItemRef {
                id: ItemId(id),
                source: IconSourceKey::FileId {
                    volume_serial: 1,
                    file_id: u128::from(id),
                },
                path: format!(r"C:\Desktop\{full}"),
                display_name: full,
                kind: ItemKind::File,
                availability: ItemAvailability::Available,
                metadata: ItemMetadata {
                    size_bytes: size,
                    item_type: ext.to_owned(),
                    created_epoch_secs: cr,
                    modified_epoch_secs: mo,
                    added_epoch_secs: ad,
                    usage_count: usage,
                },
                manual_order: order,
            }
        })
}

proptest! {
    #[test]
    fn natural_ci_is_a_strict_total_order(
        a in "[A-Za-z0-9_\\.]{0,12}",
        b in "[A-Za-z0-9_\\.]{0,12}",
        c in "[A-Za-z0-9_\\.]{0,12}",
    ) {
        prop_assert_eq!(cmp_name_natural_ci(&a, &a), Ordering::Equal);
        prop_assert_eq!(cmp_name_natural_ci(&a, &b), cmp_name_natural_ci(&b, &a).reverse());
        if cmp_name_natural_ci(&a, &b) == Ordering::Less
            && cmp_name_natural_ci(&b, &c) == Ordering::Less
        {
            prop_assert_eq!(cmp_name_natural_ci(&a, &c), Ordering::Less);
        }
    }

    #[test]
    fn sort_modes_are_permutation_invariant_total_orders(
        items in prop::collection::vec(item_strategy(0), 2..12),
        mode in sort_mode_strategy(),
        descending in any::<bool>(),
    ) {
        let mut map = BTreeMap::new();
        let mut ids = Vec::new();
        for (idx, mut it) in items.into_iter().enumerate() {
            let id = ItemId((idx as u64) + 1);
            it.id = id;
            it.source = IconSourceKey::FileId { volume_serial: 1, file_id: u128::from(id.0) };
            ids.push(id);
            map.insert(id, it);
        }
        let sort = TabSort { mode, descending };

        // Total order transitivity on triples.
        if ids.len() >= 3 {
            let (a, b, c) = (&map[&ids[0]], &map[&ids[1]], &map[&ids[2]]);
            prop_assert_eq!(compare_items(a, b, sort), compare_items(b, a, sort).reverse());
            if compare_items(a, b, sort) == Ordering::Less
                && compare_items(b, c, sort) == Ordering::Less
            {
                prop_assert_eq!(compare_items(a, c, sort), Ordering::Less);
            }
        }

        // Permutation invariance & ReverseOrder == None.rev().
        let mut forward = ids.clone();
        let mut reversed_input = ids.clone();
        reversed_input.reverse();
        sort_item_ids_in_place(&mut forward, &map, sort);
        sort_item_ids_in_place(&mut reversed_input, &map, sort);
        prop_assert_eq!(&forward, &reversed_input);

        if mode == SortMode::ReverseOrder && !descending {
            let mut none_ids = ids;
            sort_item_ids_in_place(&mut none_ids, &map, TabSort { mode: SortMode::None, descending: false });
            none_ids.reverse();
            prop_assert_eq!(forward, none_ids);
        }
    }

    #[test]
    fn instant_filter_is_case_insensitive_and_monotonic(
        item in item_strategy(7),
        tok1 in "[A-Za-z0-9]{1,4}",
        tok2 in "[A-Za-z0-9]{1,4}",
    ) {
        let mut map = BTreeMap::new();
        map.insert(item.id, item.clone());
        let tab = deskr_core::DesktopTab {
            id: TabId(1),
            name: "T".into(),
            source: TabSource::Manual,
            sort: TabSort::default(),
            view: ViewMode::default(),
            item_ids: vec![item.id],
        };

        let mut f1 = InstantFilter::new();
        let mut f_upper = InstantFilter::new();
        let mut f_both = InstantFilter::new();
        f1.set_query(&tok1);
        f_upper.set_query(&tok1.to_uppercase());
        f_both.set_query(&format!("{tok1} {tok2}"));

        prop_assert_eq!(f1.matches_item(&item), f_upper.matches_item(&item));
        if f_both.matches_item(&item) {
            prop_assert!(f1.matches_item(&item));
        }

        let mut out = Vec::new();
        f1.filter_tab_into(&tab, &map, &mut out);
        prop_assert!(out.len() <= 1);
    }

    #[test]
    fn rule_algebra_and_routing_preserve_invariants_without_auto_snapshots(
        exts in prop::collection::vec(prop_oneof![Just("png"), Just("mp4"), Just("txt"), Just("zip")], 1..15),
    ) {
        let mut doc = DesktopDocument::new(8);
        let _media = doc.init_canonical_media_demo(placement()).expect("media demo");
        let portal_box = doc.create_box("Portal", "Main", placement()).expect("portal box").0;
        let portal_tab = doc
            .add_tab(
                portal_box,
                "Files",
                TabSource::FolderPortal {
                    root_path: r"D:\Portal".into(),
                    recursive: false,
                    include_globs: Vec::new(),
                    exclude_globs: Vec::new(),
                },
            )
            .expect("portal tab");

        let ctx = RuleEvalContext { now_epoch_secs: 5_000 };
        for (i, ext) in exts.iter().enumerate() {
            let obs = ItemObservation {
                source: IconSourceKey::FileId { volume_serial: 1, file_id: (i as u128) + 1 },
                path: format!(r"C:\Desktop\f_{i}.{ext}"),
                display_name: format!("f_{i}.{ext}"),
                kind: ItemKind::File,
                metadata: ItemMetadata { size_bytes: 64, ..ItemMetadata::default() },
            };
            doc.route_desktop_observation(obs, "Inbox", placement(), ctx).expect("route");
        }
        let portal_obs = vec![ItemObservation {
            source: IconSourceKey::FileId { volume_serial: 2, file_id: 999 },
            path: r"D:\Portal\ext_img.png".into(),
            display_name: "ext_img.png".into(),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        }];
        doc.apply_portal_snapshot(portal_tab, portal_obs, 5_000).expect("portal sync");
        doc.sync_rule_tabs(None, ctx).expect("rule sync");

        prop_assert!(doc.state().validate_invariants().is_ok());
        prop_assert!(doc.snapshots().is_empty());

        // Double negation & sorted_tab_items sanity check.
        if let Some(any_item) = doc.state().items.values().next() {
            let r = RuleExpr::Category(ItemCategory::Image);
            let nn = RuleExpr::Not(Box::new(RuleExpr::Not(Box::new(r.clone()))));
            prop_assert_eq!(evaluate_rule(&r, any_item, ctx), evaluate_rule(&nn, any_item, ctx));
        }
        let mut buf = Vec::new();
        sorted_tab_items(&doc.state().boxes[0].tabs[0], &doc.state().items, &mut buf);
    }
}
