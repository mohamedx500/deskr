use super::*;
use crate::document_routing::RouteDestination;
use crate::items::{ItemKind, ItemMetadata};
use crate::layout::{BoxPlacement, RectDip};
use crate::model::{IconSourceKey, TabId};
use crate::tabs::ItemCategory;

fn default_placement() -> BoxPlacement {
    BoxPlacement {
        monitor_id: "DISPLAY1".into(),
        rect_dip: RectDip {
            x: 32.0,
            y: 32.0,
            width: 360.0,
            height: 260.0,
        },
        z_order: 0,
        frozen: false,
        rolled_up: false,
        visible: true,
        ..BoxPlacement::default()
    }
}

fn obs(path: &str, name: &str, file_id: u128, size: u64) -> ItemObservation {
    ItemObservation {
        source: IconSourceKey::FileId {
            volume_serial: 1,
            file_id,
        },
        path: path.to_owned(),
        display_name: name.to_owned(),
        kind: ItemKind::File,
        metadata: ItemMetadata {
            size_bytes: size,
            ..ItemMetadata::default()
        },
    }
}

fn setup_portal_and_media_doc() -> (
    DesktopDocument,
    crate::document_routing::CanonicalMediaDemoIds,
    TabId,
) {
    let mut doc = DesktopDocument::new(8);
    let media = doc
        .init_canonical_media_demo(default_placement())
        .expect("canonical media demo");
    let (portal_box, _) = doc
        .create_box("Downloads", "Main", default_placement())
        .expect("portal box");
    let portal_tab = doc
        .add_tab(
            portal_box,
            "ImagesPortal",
            TabSource::FolderPortal {
                root_path: r"D:\Downloads".into(),
                recursive: false,
                include_globs: vec!["*.png".into()],
                exclude_globs: vec!["*_skip.png".into()],
            },
        )
        .expect("portal tab");
    (doc, media, portal_tab)
}

#[test]
fn portal_snapshot_syncs_prunes_and_does_not_leak_into_rule_tabs() {
    let (mut doc, media, portal_tab) = setup_portal_and_media_doc();
    let r1 = doc
        .apply_portal_snapshot(
            portal_tab,
            vec![
                obs(r"D:\Downloads\pic1.png", "pic1.png", 10, 100),
                obs(r"D:\Downloads\pic_skip.png", "pic_skip.png", 11, 100),
                obs(r"D:\Downloads\Sub\pic2.png", "pic2.png", 12, 100),
                obs(r"D:\Downloads\notes.txt", "notes.txt", 13, 100),
            ],
            500,
        )
        .expect("portal snapshot 1");
    assert_eq!(r1.added, 1);
    assert!(r1.changed);
    assert!(doc.state().validate_invariants().is_ok());

    let r2 = doc
        .apply_portal_snapshot(
            portal_tab,
            vec![obs(r"D:\Downloads\pic1.png", "pic1.png", 10, 100)],
            501,
        )
        .expect("portal snapshot 2");
    assert!(!r2.changed);

    let rule_sync = doc
        .sync_rule_tabs(
            None,
            RuleEvalContext {
                now_epoch_secs: 600,
            },
        )
        .expect("sync rule tabs");
    assert!(!rule_sync.changed);
    assert!(
        doc.state().boxes[0]
            .tabs
            .iter()
            .find(|t| t.id == media.pictures_tab)
            .is_some_and(|t| t.item_ids.is_empty())
    );

    let portal_item_id = doc.state().boxes[1].tabs[1].item_ids[0];
    assert!(
        doc.remove_tab_item_and_prune(portal_tab, portal_item_id)
            .expect("prune")
    );
    assert!(doc.state().items.is_empty());
    assert!(doc.state().validate_invariants().is_ok());
    assert!(doc.snapshots().is_empty());
}

#[test]
fn inbox_routing_routes_media_to_canonical_demo() {
    let mut doc = DesktopDocument::new(8);
    let media = doc
        .init_canonical_media_demo(default_placement())
        .expect("media demo");
    let ctx = RuleEvalContext {
        now_epoch_secs: 1_000,
    };

    let pic_out = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\photo.png", "photo.png", 201, 50),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("route photo");
    assert_eq!(
        pic_out.destination,
        RouteDestination::RuleTabs(vec![media.pictures_tab])
    );

    let vid_out = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\movie.mp4", "movie.mp4", 202, 500),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("route video");
    assert_eq!(
        vid_out.destination,
        RouteDestination::RuleTabs(vec![media.videos_tab])
    );
    assert!(doc.state().validate_invariants().is_ok());
    assert!(doc.snapshots().is_empty());
}

#[test]
fn inbox_routing_fallback_preserves_manual_uniqueness() {
    let mut doc = DesktopDocument::new(8);
    let ctx = RuleEvalContext {
        now_epoch_secs: 1_000,
    };
    let txt_out = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\todo.txt", "todo.txt", 203, 12),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("route txt");
    let RouteDestination::InboxTab {
        tab_id: inbox_tab,
        created_inbox,
        ..
    } = txt_out.destination
    else {
        panic!("expected InboxTab");
    };
    assert!(created_inbox);

    let renamed = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\todo_v2.txt", "todo_v2.txt", 203, 24),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("re-route renamed");
    assert_eq!(
        renamed.destination,
        RouteDestination::ExistingManualTab(inbox_tab)
    );
    assert!(!renamed.is_new_item);
    assert!(doc.state().validate_invariants().is_ok());
    assert!(doc.snapshots().is_empty());
}

#[test]
fn canonical_media_portal_demo_and_rule_rescue_preserve_invariants() {
    let mut doc = DesktopDocument::new(8);
    let ids = doc
        .build_canonical_media_portal_demo(
            r"C:\Users\Demo\Pictures",
            r"C:\Users\Demo\Videos",
            default_placement(),
        )
        .expect("portal demo");
    assert_ne!(ids.pictures_tab, TabId(0));
    assert_ne!(ids.videos_tab, ids.pictures_tab);
    assert!(doc.state().validate_invariants().is_ok());

    // Verify sync_rule_tabs rescues orphaned rule items into fallback manual tab.
    let (inbox_box, inbox_tab) = doc
        .create_box("Inbox", "Inbox", default_placement())
        .expect("inbox");
    let rule_tab = doc
        .add_tab(
            inbox_box,
            "Images",
            TabSource::RuleBased {
                rules: vec![RuleExpr::Category(ItemCategory::Image)],
                match_all: true,
            },
        )
        .expect("rule tab");
    let item_id = doc
        .add_item(
            rule_tab,
            obs(r"C:\Desktop\img.png", "img.png", 900, 10),
            100,
        )
        .expect("add img");
    // Rename item to .txt so it no longer matches Image rule, then sync with fallback.
    doc.reconcile_item(obs(r"C:\Desktop\img.txt", "img.txt", 900, 10));
    let report = doc
        .sync_rule_tabs(
            Some(inbox_tab),
            RuleEvalContext {
                now_epoch_secs: 200,
            },
        )
        .expect("sync rule tabs");
    assert!(report.changed);
    assert!(doc.state().items.contains_key(&item_id));
    assert!(doc.state().validate_invariants().is_ok());
}

#[test]
fn route_desktop_observation_tracks_changed_on_noop_missing_recovery_and_metadata() {
    let mut doc = DesktopDocument::new(8);
    let ctx = RuleEvalContext {
        now_epoch_secs: 1_000,
    };
    let initial = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\note.txt", "note.txt", 301, 10),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("initial");
    assert!(initial.is_new_item && initial.changed);

    let noop = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\note.txt", "note.txt", 301, 10),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("noop");
    assert!(!noop.is_new_item && !noop.changed);

    doc.mark_item_missing(initial.item_id, 1_050)
        .expect("mark missing");
    let recovered = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\note.txt", "note.txt", 301, 10),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("recovered");
    assert!(!recovered.is_new_item && recovered.changed);

    let meta_updated = doc
        .route_desktop_observation(
            obs(r"C:\Desktop\note.txt", "note.txt", 301, 25),
            "Inbox",
            default_placement(),
            ctx,
        )
        .expect("meta updated");
    assert!(!meta_updated.is_new_item && meta_updated.changed);
}

#[test]
fn add_item_manual_order_avoids_collisions_after_delete() {
    let mut doc = DesktopDocument::new(8);
    let (_box_id, tab_id) = doc
        .create_box("Box", "Manual", default_placement())
        .expect("box");
    let first = doc
        .add_item(tab_id, obs(r"C:\Desktop\a.txt", "a.txt", 1, 10), 100)
        .expect("first");
    let second = doc
        .add_item(tab_id, obs(r"C:\Desktop\b.txt", "b.txt", 2, 10), 101)
        .expect("second");
    assert_eq!(doc.state().items[&first].manual_order, 0);
    assert_eq!(doc.state().items[&second].manual_order, 1);

    assert!(doc.remove_tab_item_and_prune(tab_id, first).expect("prune"));
    let third = doc
        .add_item(tab_id, obs(r"C:\Desktop\c.txt", "c.txt", 3, 10), 102)
        .expect("third");
    assert!(doc.state().items[&third].manual_order > doc.state().items[&second].manual_order);
}
