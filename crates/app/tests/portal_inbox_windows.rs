//! End-to-end live Windows `WindowsFileWatcher` + `WindowsFilesystem` + `PortalInboxCoordinator` tests.
#![cfg(windows)]

#[path = "common/windows_causal_support.rs"]
mod causal_support;
#[path = "common/windows_portal_support.rs"]
mod support;

use std::fs;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{DesktopDocument, ItemAvailability};
use deskr_features::persistence::DebouncedPersistence;
use support::{
    TempWorkspace, opt_in_inbox_cfg, placement, seed_windows_observation, setup_live_demo_coord,
    setup_live_workspace, spawn_live_coord, swap_and_delete_pair, tab_names,
    verify_live_filesystem_mutations, verify_live_missing_recovery, wait_and_apply,
    wait_apply_count,
};

#[test]
fn default_boxes_config_never_populates_inbox_with_desktop_icons() {
    let ws = TempWorkspace::new().expect("temp ws");
    fs::write(ws.user_desktop.join("user_shortcut.lnk"), b"u").expect("write user");
    fs::write(ws.public_desktop.join("pub_shortcut.lnk"), b"p").expect("write pub");
    let mut doc = DesktopDocument::new(8);
    let _ = doc
        .create_box("My Empty Box", "Main", placement())
        .expect("create empty box");
    let cfg = BoxesConfig::default();
    assert!(!cfg.auto_route_desktop_to_inbox);
    let mut coord = spawn_live_coord(&ws).expect("coord");
    coord.sync_watches(&doc, &cfg).expect("sync");
    assert_eq!(coord.active_watch_count(), 0);
    let init = coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 500)
        .expect("reconcile");
    assert!(!init.changed);
    assert_eq!(doc.state().boxes.len(), 1);
    assert!(doc.state().boxes[0].tabs[0].item_ids.is_empty());
    coord.stop();
}

#[test]
fn live_windows_watcher_and_portal_inbox_coordinator_end_to_end() {
    let (ws, mut doc, pictures_tab, pics_rule_tab, mut coord) =
        setup_live_workspace().expect("setup live workspace");
    let cfg = opt_in_inbox_cfg();
    let mut persist = DebouncedPersistence::default();
    coord.sync_watches(&doc, &cfg).expect("sync live watches");
    assert_eq!(coord.active_watch_count(), 4);

    let init = coord
        .reconcile_initial(
            &mut doc,
            &cfg,
            Some(&mut persist),
            Duration::from_secs(1),
            1_000,
        )
        .expect("initial reconcile");
    assert!(init.changed);
    assert!(persist.is_dirty());
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids.len(), 1);
    assert_eq!(doc.state().boxes[0].tabs[1].item_ids.len(), 1);

    verify_live_filesystem_mutations(
        &ws,
        &coord,
        &mut doc,
        &cfg,
        &mut persist,
        pictures_tab,
        pics_rule_tab,
    )
    .expect("live mutations");
    assert!(doc.state().validate_invariants().is_ok());
    assert!(doc.snapshots().is_empty());
    coord.stop();
}

#[test]
fn live_portal_sorting_rename_id_preservation_and_missing_recovery() {
    let ws = TempWorkspace::new().expect("temp ws");
    fs::write(ws.pictures_dir.join("b.png"), b"b").expect("write b");
    let desktop_file = ws.user_desktop.join("reappear.txt");
    fs::write(&desktop_file, b"hi").expect("write desktop");

    let mut doc = DesktopDocument::new(8);
    let media = doc
        .build_canonical_media_portal_demo(
            &ws.pictures_dir.to_string_lossy(),
            &ws.videos_dir.to_string_lossy(),
            placement(),
        )
        .expect("demo");
    let cfg = opt_in_inbox_cfg();
    let mut coord = spawn_live_coord(&ws).expect("coord");
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 2_000)
        .expect("init");

    let mut persist = DebouncedPersistence::default();
    fs::write(ws.pictures_dir.join("a.png"), b"a").expect("write a");
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 2_010).expect("create a"));
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["a.png", "b.png"]);
    let a_id = doc.state().boxes[0].tabs[0].item_ids[0];

    fs::rename(ws.pictures_dir.join("a.png"), ws.pictures_dir.join("c.png")).expect("rename a->c");
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 2_020).expect("rename"));
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["b.png", "c.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids[1], a_id);

    verify_live_missing_recovery(&coord, &mut doc, &cfg, &desktop_file).expect("missing recovery");
    coord.stop();
}

#[test]
fn live_ntfs_case_only_rename_preserves_item_id_and_metadata() {
    let ws = TempWorkspace::new().expect("temp ws");
    let alpha_path = ws.pictures_dir.join("alpha.png");
    fs::write(&alpha_path, b"alpha").expect("write alpha");

    let mut doc = DesktopDocument::new(8);
    let media = doc
        .build_canonical_media_portal_demo(
            &ws.pictures_dir.to_string_lossy(),
            &ws.videos_dir.to_string_lossy(),
            placement(),
        )
        .expect("demo");
    let mut seed = deskr_platform::DirectoryScanner::inspect_entry(
        &deskr_platform_windows::WindowsFilesystem,
        &alpha_path,
        deskr_platform::ScanOptions::default(),
    )
    .expect("inspect")
    .expect("entry")
    .to_observation();
    seed.metadata.usage_count = 7;
    let alpha_id = doc
        .add_item(media.pictures_tab, seed, 3_000)
        .expect("seed alpha");
    let cfg = BoxesConfig::default();
    let mut coord = spawn_live_coord(&ws).expect("coord");
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 3_000)
        .expect("init");

    let mut persist = DebouncedPersistence::default();
    fs::rename(&alpha_path, ws.pictures_dir.join("ALPHA.png")).expect("case-only rename");
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 3_010).expect("apply case"));
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["ALPHA.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![alpha_id]);
    assert_eq!(
        doc.state().items[&alpha_id].metadata.added_epoch_secs,
        3_000
    );
    assert_eq!(doc.state().items[&alpha_id].metadata.usage_count, 7);
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
}

#[test]
fn live_ntfs_two_file_swap_and_replace_existing_rename() {
    let ws = TempWorkspace::new().expect("temp ws");
    let first = ws.pictures_dir.join("first.png");
    let second = ws.pictures_dir.join("second.png");
    let tmp = ws.pictures_dir.join("swap_tmp.png");
    fs::write(&first, b"first").expect("write first");
    fs::write(&second, b"second").expect("write second");

    let mut doc = DesktopDocument::new(8);
    let media = doc
        .build_canonical_media_portal_demo(
            &ws.pictures_dir.to_string_lossy(),
            &ws.videos_dir.to_string_lossy(),
            placement(),
        )
        .expect("demo");
    let cfg = opt_in_inbox_cfg();
    let mut coord = spawn_live_coord(&ws).expect("coord");
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 4_000)
        .expect("init");
    let first_id = doc.state().boxes[0].tabs[0].item_ids[0];
    let second_id = doc.state().boxes[0].tabs[0].item_ids[1];

    let mut persist = DebouncedPersistence::default();
    fs::rename(&first, &tmp).expect("first -> tmp");
    fs::rename(&second, &first).expect("second -> first");
    fs::rename(&tmp, &second).expect("tmp -> second");
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 4_010).expect("apply swap"));
    assert_eq!(
        tab_names(&doc, media.pictures_tab),
        vec!["first.png", "second.png"]
    );
    assert_eq!(
        doc.state().boxes[0].tabs[0].item_ids,
        vec![second_id, first_id]
    );
    assert!(doc.state().validate_invariants().is_ok());

    fs::rename(&first, &second).expect("overwrite second with first");
    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 4_020).expect("apply overwrite"));
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["second.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![second_id]);
    assert!(!doc.state().items.contains_key(&first_id));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
}

#[test]
fn live_ntfs_swap_then_delete_in_one_burst() {
    let ws = TempWorkspace::new().expect("temp ws");
    for (p, b) in [
        (ws.pictures_dir.join("a.png"), b"a" as &[u8]),
        (ws.pictures_dir.join("b.png"), b"b"),
        (ws.user_desktop.join("d1.txt"), b"d1"),
        (ws.user_desktop.join("d2.txt"), b"d2"),
    ] {
        fs::write(p, b).expect("seed");
    }
    let (mut doc, media, cfg, mut coord) = setup_live_demo_coord(&ws).expect("setup");
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 4_500)
        .expect("init");
    let (pa_id, pb_id) = (
        doc.state().boxes[0].tabs[0].item_ids[0],
        doc.state().boxes[0].tabs[0].item_ids[1],
    );
    let (da_id, db_id) = (
        doc.state().boxes[1].tabs[0].item_ids[0],
        doc.state().boxes[1].tabs[0].item_ids[1],
    );

    swap_and_delete_pair(&ws.pictures_dir, "a.png", "b.png").expect("swap pics");
    swap_and_delete_pair(&ws.user_desktop, "d1.txt", "d2.txt").expect("swap desk");

    let mut persist = DebouncedPersistence::default();
    assert_eq!(
        wait_apply_count(&coord, &mut doc, &cfg, &mut persist, 4_510, 2).expect("apply"),
        2
    );
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["b.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![pa_id]);
    assert!(!doc.state().items.contains_key(&pb_id));
    assert_eq!(doc.state().items[&da_id].display_name, "d2.txt");
    assert_eq!(
        doc.state().items[&da_id].availability,
        ItemAvailability::Available
    );
    assert!(matches!(
        doc.state().items[&db_id].availability,
        ItemAvailability::Missing { .. }
    ));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
}

#[test]
fn live_ntfs_rename_then_case_rename_in_one_burst() {
    let ws = TempWorkspace::new().expect("temp ws");
    let (a_path, d1_path) = (
        ws.pictures_dir.join("a.png"),
        ws.user_desktop.join("d1.txt"),
    );
    fs::write(&a_path, b"a").expect("write a");
    fs::write(&d1_path, b"d1").expect("write d1");
    let (mut doc, media, cfg, mut coord) = setup_live_demo_coord(&ws).expect("setup");
    let a_id = doc
        .add_item(
            media.pictures_tab,
            seed_windows_observation(&a_path, 9).expect("obs"),
            5_000,
        )
        .expect("seed a");
    let d1_id = doc
        .route_desktop_observation(
            seed_windows_observation(&d1_path, 11).expect("obs d"),
            &cfg.inbox_box_name,
            placement(),
            deskr_core::RuleEvalContext {
                now_epoch_secs: 5_000,
            },
        )
        .expect("seed d")
        .item_id;
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 5_000)
        .expect("init");
    fs::rename(&a_path, ws.pictures_dir.join("b.png")).expect("a->b");
    fs::rename(ws.pictures_dir.join("b.png"), ws.pictures_dir.join("B.png")).expect("b->B");
    fs::rename(&d1_path, ws.user_desktop.join("d2.txt")).expect("d1->d2");
    fs::rename(
        ws.user_desktop.join("d2.txt"),
        ws.user_desktop.join("D2.txt"),
    )
    .expect("d2->D2");
    let mut persist = DebouncedPersistence::default();
    assert_eq!(
        wait_apply_count(&coord, &mut doc, &cfg, &mut persist, 5_010, 2).expect("apply"),
        2
    );
    assert_eq!(tab_names(&doc, media.pictures_tab), vec!["B.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![a_id]);
    assert_eq!(doc.state().items[&a_id].metadata.added_epoch_secs, 5_000);
    assert_eq!(doc.state().items[&a_id].metadata.usage_count, 9);
    assert_eq!(doc.state().items[&d1_id].display_name, "D2.txt");
    assert_eq!(doc.state().items[&d1_id].metadata.added_epoch_secs, 5_000);
    assert_eq!(doc.state().items[&d1_id].metadata.usage_count, 11);
    assert_eq!(
        doc.state().items[&d1_id].availability,
        ItemAvailability::Available
    );
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
}

#[test]
fn live_ntfs_created_case_rename_and_distinct_file_id_replacement() {
    let ws = TempWorkspace::new().expect("temp ws");
    let x_path = ws.pictures_dir.join("x.png");
    let y_path = ws.pictures_dir.join("y.png");
    fs::write(&x_path, b"old_x").expect("write x");
    fs::write(&y_path, b"new_y").expect("write y");
    let mut doc = DesktopDocument::new(8);
    let media = doc
        .build_canonical_media_portal_demo(
            &ws.pictures_dir.to_string_lossy(),
            &ws.videos_dir.to_string_lossy(),
            placement(),
        )
        .expect("demo");
    let cfg = opt_in_inbox_cfg();
    let mut coord = spawn_live_coord(&ws).expect("coord");
    coord.sync_watches(&doc, &cfg).expect("sync");
    coord
        .reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 6_000)
        .expect("init");
    let (x_id, y_id) = (
        doc.state().boxes[0].tabs[0].item_ids[0],
        doc.state().boxes[0].tabs[0].item_ids[1],
    );

    let mut persist = DebouncedPersistence::default();
    fs::write(ws.pictures_dir.join("fresh.png"), b"fresh").expect("write fresh");
    fs::rename(
        ws.pictures_dir.join("fresh.png"),
        ws.pictures_dir.join("FRESH.png"),
    )
    .expect("case fresh");
    fs::remove_file(&x_path).expect("rm x");
    fs::rename(&y_path, &x_path).expect("y->x");

    assert!(wait_and_apply(&coord, &mut doc, &cfg, &mut persist, 6_010).expect("apply"));
    assert_eq!(
        tab_names(&doc, media.pictures_tab),
        vec!["FRESH.png", "x.png"]
    );
    assert!(!doc.state().items.contains_key(&x_id));
    assert!(doc.state().boxes[0].tabs[0].item_ids.contains(&y_id));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
}

#[test]
fn live_ntfs_vacated_slot_refill_then_case_rename() {
    causal_support::run_live_vacated_slot_refill_then_case_rename().expect("refill case rename");
}

#[test]
fn live_ntfs_swap_plus_case_rename() {
    causal_support::run_live_swap_plus_case_rename().expect("swap plus case rename");
}

#[test]
fn live_ntfs_3file_rotation_delete_and_case_rename() {
    causal_support::run_live_3file_rotation_and_case_rename().expect("3file rotation case");
    causal_support::run_live_3file_rotation_plus_delete().expect("3file rotation delete");
}
