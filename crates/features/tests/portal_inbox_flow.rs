//! Portable integration tests for `WatcherCoalescer`, `TabSourceCoordinator`, and `PortalInboxCoordinator`.

mod common;
#[path = "common/edge_causal.rs"]
mod edge_causal;
#[path = "common/edge_coalesce.rs"]
mod edge_coalesce;
#[path = "common/edge_flow.rs"]
mod edge_flow;
#[path = "common/mock_flow.rs"]
mod mock_flow;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use common::{MockFs, first_tab_names, make_entry, test_placement as placement, wait_batches};
use deskr_core::config::BoxesConfig;
use deskr_core::{DesktopDocument, ItemAvailability};
use deskr_features::persistence::DebouncedPersistence;
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_features::tab_sources::TabSourceCoordinator;
use deskr_features::watcher_coalescer::{CoalescerConfig, coalesce_single_event};
use deskr_platform::{DirectoryScanner, FileWatcher, WatchEvent};

#[test]
fn coalescer_collapses_bursts_and_overflow_rescan() {
    let mut ops = Vec::new();
    let p1 = PathBuf::from(r"C:\Temp\tmp.txt");
    let p2 = PathBuf::from(r"C:\Temp\final.txt");
    coalesce_single_event(&mut ops, WatchEvent::Created(p1.clone()));
    coalesce_single_event(&mut ops, WatchEvent::Modified(p1.clone()));
    coalesce_single_event(
        &mut ops,
        WatchEvent::Renamed {
            old_path: p1.clone(),
            new_path: p2.clone(),
        },
    );
    assert_eq!(ops, vec![WatchEvent::Created(p2.clone())]);

    coalesce_single_event(&mut ops, WatchEvent::Removed(p2.clone()));
    assert!(ops.is_empty());

    coalesce_single_event(&mut ops, WatchEvent::Created(p1.clone()));
    coalesce_single_event(&mut ops, WatchEvent::OverflowRescanRequired);
    assert_eq!(ops, vec![WatchEvent::OverflowRescanRequired]);

    let mut rt = Vec::new();
    coalesce_single_event(
        &mut rt,
        WatchEvent::Renamed {
            old_path: p1.clone(),
            new_path: p2.clone(),
        },
    );
    coalesce_single_event(
        &mut rt,
        WatchEvent::Renamed {
            old_path: p2,
            new_path: p1.clone(),
        },
    );
    assert_eq!(rt, vec![WatchEvent::Modified(p1)]);
}

#[test]
fn portal_inbox_coordinator_routes_public_desktop_portals_and_invalidates_icons() {
    let (fs, mut doc, media_pics, portal_tab, mut cfg, mut persist, mut coord) =
        mock_flow::setup_mock_coordinator().expect("setup");

    coord.sync_watches(&doc, &cfg).expect("sync watches");
    assert_eq!(coord.active_watch_count(), 3);
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(coord.coalescer_wakeup_count(), 0);

    let init = coord
        .reconcile_initial(
            &mut doc,
            &cfg,
            Some(&mut persist),
            Duration::from_secs(1),
            100,
        )
        .expect("reconcile_initial");
    assert!(init.changed);
    assert!(persist.is_dirty());
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids.len(), 1);
    assert_eq!(doc.state().boxes[1].tabs[1].item_ids.len(), 1);

    mock_flow::verify_icon_invalidation(&fs, &coord, &mut doc, &cfg, &mut persist).expect("icon");
    let shot_id = mock_flow::verify_file_id_restore(&fs, &coord, &mut doc, &cfg).expect("restore");
    mock_flow::verify_public_desktop_gating_and_query(
        &mut coord,
        &mut doc,
        &mut cfg,
        &mut persist,
        media_pics,
        portal_tab,
        shot_id,
    )
    .expect("gating");
    assert!(doc.state().validate_invariants().is_ok());
    assert!(doc.snapshots().is_empty());
    coord.stop();
}

#[test]
fn portal_live_created_sorts_and_renamed_preserves_item_id() {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\b.png", 301, 100, 10);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement());
    let cfg = BoxesConfig::default();
    let mut coord = PortalInboxCoordinator::new(
        Arc::clone(&fs) as Arc<dyn FileWatcher>,
        Arc::clone(&fs) as Arc<dyn DirectoryScanner>,
        CoalescerConfig {
            coalesce_window: Duration::from_millis(40),
            max_burst: Duration::from_millis(120),
        },
        placement(),
        None,
    )
    .expect("coord");
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 10)
        .expect("init");

    fs.put_file(r"D:\Pics\a.png", 302, 100, 11);
    fs.emit(
        r"D:\Pics",
        vec![WatchEvent::Created(r"D:\Pics\a.png".into())],
    );
    let b1 = wait_batches(&coord);
    coord
        .apply_batches(&b1, &mut doc, &cfg, None, Duration::from_secs(2), 11)
        .expect("c");
    assert_eq!(first_tab_names(&doc), vec!["a.png", "b.png"]);
    let a_id = doc.state().boxes[0].tabs[0].item_ids[0];

    fs.remove_file(r"D:\Pics\a.png");
    fs.put_file(r"D:\Pics\c.png", 302, 100, 12);
    fs.emit(
        r"D:\Pics",
        vec![WatchEvent::Renamed {
            old_path: r"D:\Pics\a.png".into(),
            new_path: r"D:\Pics\c.png".into(),
        }],
    );
    let b2 = wait_batches(&coord);
    let rep = coord
        .apply_batches(&b2, &mut doc, &cfg, None, Duration::from_secs(3), 12)
        .expect("rename");
    assert!(rep.changed);
    assert_eq!(first_tab_names(&doc), vec!["b.png", "c.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids[1], a_id);
    assert_eq!(doc.state().items[&a_id].metadata.added_epoch_secs, 11);
    coord.stop();
}

fn run_snap(
    tc: &mut TabSourceCoordinator,
    obs: Vec<deskr_core::ItemObservation>,
    doc: &mut DesktopDocument,
    cfg: &BoxesConfig,
    t: u64,
) -> Result<(usize, bool), deskr_features::FeatureError> {
    let mut p = DebouncedPersistence::default();
    let roots = [r"C:\Users\Demo\Desktop".to_owned()];
    let n = tc.reconcile_desktop_snapshot(
        obs,
        Vec::new(),
        &roots,
        doc,
        &mut p,
        cfg,
        placement(),
        Duration::from_secs(t),
        t,
    )?;
    Ok((n, p.is_dirty()))
}

#[test]
fn missing_to_available_recovery_marks_persistence_dirty_and_noop_stays_clean() {
    let mut doc = DesktopDocument::new(8);
    let mut tc = TabSourceCoordinator::new();
    let cfg = BoxesConfig::default();
    let obs = make_entry(r"C:\Users\Demo\Desktop\user.txt", 777, 12, 50).to_observation();
    assert_eq!(
        run_snap(&mut tc, vec![obs.clone()], &mut doc, &cfg, 50).expect("init"),
        (0, true)
    );
    assert_eq!(
        run_snap(&mut tc, vec![obs.clone()], &mut doc, &cfg, 51).expect("noop"),
        (0, false)
    );
    assert_eq!(
        run_snap(&mut tc, Vec::new(), &mut doc, &cfg, 52).expect("miss"),
        (1, true)
    );
    assert_eq!(
        run_snap(&mut tc, vec![obs], &mut doc, &cfg, 53).expect("rec"),
        (0, true)
    );
}

#[test]
fn coalescer_cancels_removed_on_case_only_rename() {
    let lower = PathBuf::from(r"D:\Pics\a.png");
    let upper = PathBuf::from(r"D:\Pics\A.png");
    let other = PathBuf::from(r"D:\Pics\b.png");

    let mut ntfs_case = Vec::new();
    coalesce_single_event(&mut ntfs_case, WatchEvent::Removed(lower.clone()));
    coalesce_single_event(
        &mut ntfs_case,
        WatchEvent::Renamed {
            old_path: lower.clone(),
            new_path: upper.clone(),
        },
    );
    assert_eq!(ntfs_case, vec![WatchEvent::Modified(upper.clone())]);

    let mut create_then_case = Vec::new();
    coalesce_single_event(&mut create_then_case, WatchEvent::Created(lower.clone()));
    coalesce_single_event(&mut create_then_case, WatchEvent::Removed(lower.clone()));
    coalesce_single_event(
        &mut create_then_case,
        WatchEvent::Renamed {
            old_path: lower.clone(),
            new_path: upper.clone(),
        },
    );
    assert_eq!(create_then_case, vec![WatchEvent::Modified(upper)]);

    let mut rename_rem_rename = Vec::new();
    coalesce_single_event(
        &mut rename_rem_rename,
        WatchEvent::Renamed {
            old_path: lower.clone(),
            new_path: other.clone(),
        },
    );
    coalesce_single_event(&mut rename_rem_rename, WatchEvent::Removed(other.clone()));
    coalesce_single_event(
        &mut rename_rem_rename,
        WatchEvent::Renamed {
            old_path: other,
            new_path: lower,
        },
    );
    assert_eq!(rename_rem_rename.len(), 2);
}

#[test]
fn portal_case_only_rename_after_removed_preserves_item_id_and_usage() {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\a.png", 501, 100, 10);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement());
    let cfg = BoxesConfig::default();
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc).expect("coord");
    let mut pre_obs = make_entry(r"D:\Pics\a.png", 501, 100, 10).to_observation();
    pre_obs.metadata.usage_count = 7;
    let a_id = doc
        .add_item(doc.state().boxes[0].tabs[0].id, pre_obs, 50)
        .expect("seed");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 50)
        .expect("init");

    fs.remove_file(r"D:\Pics\a.png");
    fs.put_file(r"D:\Pics\A.png", 501, 100, 10);
    fs.emit(
        r"D:\Pics",
        vec![
            WatchEvent::Removed(PathBuf::from(r"D:\Pics\a.png")),
            WatchEvent::Renamed {
                old_path: PathBuf::from(r"D:\Pics\a.png"),
                new_path: PathBuf::from(r"D:\Pics\A.png"),
            },
        ],
    );
    let batches = wait_batches(&coord);
    let rep = coord
        .apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 99)
        .expect("apply");
    assert!(rep.changed);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![a_id]);
    assert_eq!(doc.state().items[&a_id].display_name, "A.png");
    assert_eq!(doc.state().items[&a_id].metadata.added_epoch_secs, 50);
    assert_eq!(doc.state().items[&a_id].metadata.usage_count, 7);
    assert_eq!(
        doc.state().items[&a_id].availability,
        ItemAvailability::Available
    );
    coord.stop();
}

#[test]
fn portal_two_file_swap_preserves_both_items_and_ids() {
    edge_flow::run_two_file_swap().expect("swap");
}

#[test]
fn portal_and_desktop_replace_existing_rename_handle_overwritten_item() {
    edge_flow::run_replace_existing_rename().expect("replace");
}

#[test]
fn burst_coalescer_handles_created_removed_case_rename_and_swap_delete() {
    edge_coalesce::run_burst_coalescer_edge_sequences();
}

#[test]
fn mock_swap_and_delete_preserves_surviving_file() {
    edge_flow::run_mock_swap_and_delete(false).expect("coalesced swap delete");
    edge_flow::run_mock_swap_and_delete(true).expect("direct swap delete");
}

#[test]
fn mock_rename_then_case_rename_preserves_item_id_and_usage() {
    edge_flow::run_mock_rename_then_case_rename(false).expect("coalesced case rename");
    edge_flow::run_mock_rename_then_case_rename(true).expect("direct case rename");
}

#[test]
fn desktop_path_fallback_rename_marks_old_missing_and_new_available() {
    edge_coalesce::run_desktop_path_fallback_rename().expect("path fallback");
}

#[test]
fn removed_then_created_different_file_id_and_transient_create_case_rename() {
    edge_coalesce::run_removed_then_created_and_transient_create_case_rename()
        .expect("replace and transient create");
}

#[test]
fn burst_coalescer_preserves_causal_order_across_refill_swap_and_rotation() {
    edge_causal::run_burst_coalescer_causal_variants();
}

#[test]
fn mock_vacated_slot_refill_then_case_rename_preserves_both_items() {
    edge_causal::run_mock_vacated_slot_refill_then_case_rename().expect("refill case rename");
}

#[test]
fn mock_swap_plus_case_rename_preserves_both_desktop_items() {
    edge_causal::run_mock_swap_plus_case_rename().expect("swap plus case rename");
}

#[test]
fn direct_uncoalesced_reverse_swap_delete_preserves_surviving_portal_id() {
    edge_causal::run_direct_uncoalesced_reverse_swap_delete().expect("reverse swap delete");
}

#[test]
fn overlay_desktop_watch_flags_desktop_changed_without_inbox_routing() {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    let mut doc = DesktopDocument::new(8);
    let _ = doc.create_box("Work", "Main", placement()).expect("box");
    let cfg = BoxesConfig::default();
    assert!(!cfg.auto_route_desktop_to_inbox);
    let mut coord = PortalInboxCoordinator::new(
        fs.clone() as Arc<dyn FileWatcher>,
        fs.clone() as Arc<dyn DirectoryScanner>,
        CoalescerConfig {
            coalesce_window: Duration::from_millis(10),
            max_burst: Duration::from_millis(20),
        },
        placement(),
        None,
    )
    .expect("coord");
    coord
        .sync_watches_with_desktop(&doc, &cfg, true)
        .expect("overlay watch");
    let created = PathBuf::from(r"C:\Users\Demo\Desktop\fresh.txt");
    fs.put_file(r"C:\Users\Demo\Desktop\fresh.txt", 901, 42, 100);
    fs.emit(r"C:\Users\Demo\Desktop", vec![WatchEvent::Created(created)]);
    let batches = wait_batches(&coord);
    let rep = coord
        .apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 100)
        .expect("apply");
    assert!(rep.desktop_changed);
    assert!(!rep.changed);
    assert!(doc.state().items.is_empty());
    coord.stop();
}
