use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{DesktopDocument, ItemAvailability, ItemId};
use deskr_features::portal_inbox::PortalInboxCoordinator;
use deskr_features::watcher_coalescer::{CoalescedWatchBatch, WatchId};
use deskr_platform::WatchEvent;

use super::common::{
    MockFs, first_tab_names, make_entry, test_placement as placement, wait_batches,
};
use super::mock_flow;

type SetupResult = Result<
    (
        Arc<MockFs>,
        DesktopDocument,
        PortalInboxCoordinator,
        [ItemId; 4],
    ),
    Box<dyn std::error::Error>,
>;

fn setup_portal_and_desktop_fs() -> SetupResult {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\a.png", 601, 100, 10);
    fs.put_file(r"D:\Pics\b.png", 602, 200, 20);
    fs.put_file(r"C:\Users\Demo\Desktop\d1.txt", 701, 10, 10);
    fs.put_file(r"C:\Users\Demo\Desktop\d2.txt", 702, 20, 20);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let cfg = BoxesConfig::default();
    let coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 70)?;
    let ids = [
        doc.state().boxes[0].tabs[0].item_ids[0],
        doc.state().boxes[0].tabs[0].item_ids[1],
        doc.state().boxes[1].tabs[0].item_ids[0],
        doc.state().boxes[1].tabs[0].item_ids[1],
    ];
    Ok((fs, doc, coord, ids))
}

pub fn run_two_file_swap() -> Result<(), Box<dyn std::error::Error>> {
    let (fs, mut doc, mut coord, [a_id, b_id, _, _]) = setup_portal_and_desktop_fs()?;
    let cfg = BoxesConfig::default();
    fs.put_file(r"D:\Pics\a.png", 602, 200, 20);
    fs.put_file(r"D:\Pics\b.png", 601, 100, 10);
    let (a, b, tmp) = (
        PathBuf::from(r"D:\Pics\a.png"),
        PathBuf::from(r"D:\Pics\b.png"),
        PathBuf::from(r"D:\Pics\swap.tmp"),
    );
    fs.emit(
        r"D:\Pics",
        vec![
            WatchEvent::Renamed {
                old_path: a.clone(),
                new_path: tmp.clone(),
            },
            WatchEvent::Renamed {
                old_path: b.clone(),
                new_path: a,
            },
            WatchEvent::Renamed {
                old_path: tmp,
                new_path: b,
            },
        ],
    );
    let batches = wait_batches(&coord);
    let rep = coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 71)?;
    assert!(rep.changed);
    assert_eq!(first_tab_names(&doc), vec!["a.png", "b.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![b_id, a_id]);
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_replace_existing_rename() -> Result<(), Box<dyn std::error::Error>> {
    let (fs, mut doc, mut coord, [a_id, b_id, d1_id, d2_id]) = setup_portal_and_desktop_fs()?;
    let cfg = BoxesConfig::default();
    fs.remove_file(r"D:\Pics\a.png");
    fs.put_file(r"D:\Pics\b.png", 601, 100, 30);
    fs.remove_file(r"C:\Users\Demo\Desktop\d1.txt");
    fs.put_file(r"C:\Users\Demo\Desktop\d2.txt", 701, 10, 30);
    fs.emit(
        r"D:\Pics",
        vec![WatchEvent::Renamed {
            old_path: r"D:\Pics\a.png".into(),
            new_path: r"D:\Pics\b.png".into(),
        }],
    );
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![WatchEvent::Renamed {
            old_path: r"C:\Users\Demo\Desktop\d1.txt".into(),
            new_path: r"C:\Users\Demo\Desktop\d2.txt".into(),
        }],
    );
    let batches = wait_batches(&coord);
    let rep = coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(3), 72)?;
    assert!(rep.changed);
    assert_eq!(first_tab_names(&doc), vec!["b.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![a_id]);
    assert!(!doc.state().items.contains_key(&b_id));
    assert_eq!(doc.state().items[&d1_id].display_name, "d2.txt");
    assert!(matches!(
        doc.state().items[&d2_id].availability,
        ItemAvailability::Missing { .. }
    ));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_mock_swap_and_delete(
    direct_uncoalesced: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let (fs, mut doc, mut coord, [a_id, b_id, d1_id, d2_id]) = setup_portal_and_desktop_fs()?;
    let cfg = BoxesConfig::default();
    fs.remove_file(r"D:\Pics\a.png");
    fs.put_file(r"D:\Pics\b.png", 601, 100, 30);
    fs.remove_file(r"C:\Users\Demo\Desktop\d1.txt");
    fs.put_file(r"C:\Users\Demo\Desktop\d2.txt", 701, 10, 30);

    let batches = if direct_uncoalesced {
        direct_swap_delete_batches()
    } else {
        emit_swap_delete(&fs);
        wait_batches(&coord)
    };
    coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 80)?;

    assert_eq!(first_tab_names(&doc), vec!["b.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![a_id]);
    assert!(!doc.state().items.contains_key(&b_id));
    assert_eq!(doc.state().items[&d1_id].display_name, "d2.txt");
    assert_eq!(
        doc.state().items[&d1_id].availability,
        ItemAvailability::Available
    );
    assert!(matches!(
        doc.state().items[&d2_id].availability,
        ItemAvailability::Missing { .. }
    ));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

fn direct_swap_delete_batches() -> Vec<CoalescedWatchBatch> {
    vec![
        CoalescedWatchBatch {
            watch_id: WatchId(1),
            root: r"C:\Users\Demo\Desktop".into(),
            needs_full_rescan: false,
            events: vec![
                WatchEvent::Renamed {
                    old_path: r"C:\Users\Demo\Desktop\d1.txt".into(),
                    new_path: r"C:\Users\Demo\Desktop\d2.txt".into(),
                },
                WatchEvent::Removed(r"C:\Users\Demo\Desktop\d2.txt".into()),
            ],
        },
        CoalescedWatchBatch {
            watch_id: WatchId(2),
            root: r"D:\Pics".into(),
            needs_full_rescan: false,
            events: vec![
                WatchEvent::Renamed {
                    old_path: r"D:\Pics\a.png".into(),
                    new_path: r"D:\Pics\b.png".into(),
                },
                WatchEvent::Removed(r"D:\Pics\b.png".into()),
            ],
        },
    ]
}

fn emit_swap_delete(fs: &MockFs) {
    let (a, b, pt) = (
        PathBuf::from(r"D:\Pics\a.png"),
        PathBuf::from(r"D:\Pics\b.png"),
        PathBuf::from(r"D:\Pics\swap.tmp"),
    );
    fs.emit(
        r"D:\Pics",
        vec![
            WatchEvent::Renamed {
                old_path: a.clone(),
                new_path: pt.clone(),
            },
            WatchEvent::Renamed {
                old_path: b.clone(),
                new_path: a.clone(),
            },
            WatchEvent::Renamed {
                old_path: pt,
                new_path: b,
            },
            WatchEvent::Removed(a),
        ],
    );
    let (d1, d2, dt) = (
        PathBuf::from(r"C:\Users\Demo\Desktop\d1.txt"),
        PathBuf::from(r"C:\Users\Demo\Desktop\d2.txt"),
        PathBuf::from(r"C:\Users\Demo\Desktop\swap.tmp"),
    );
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![
            WatchEvent::Renamed {
                old_path: d1.clone(),
                new_path: dt.clone(),
            },
            WatchEvent::Renamed {
                old_path: d2.clone(),
                new_path: d1.clone(),
            },
            WatchEvent::Renamed {
                old_path: dt,
                new_path: d2,
            },
            WatchEvent::Removed(d1),
        ],
    );
}

pub fn run_mock_rename_then_case_rename(
    direct_uncoalesced: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\a.png", 901, 100, 10);
    let mut doc = DesktopDocument::new(8);
    let media = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    let mut obs = make_entry(r"D:\Pics\a.png", 901, 100, 10).to_observation();
    obs.metadata.usage_count = 9;
    let a_id = doc.add_item(media.pictures_tab, obs, 500)?;
    let cfg = BoxesConfig::default();
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 500)?;

    fs.remove_file(r"D:\Pics\a.png");
    fs.put_file(r"D:\Pics\B.png", 901, 100, 20);
    let batches = if direct_uncoalesced {
        vec![CoalescedWatchBatch {
            watch_id: WatchId(2),
            root: r"D:\Pics".into(),
            needs_full_rescan: false,
            events: vec![
                WatchEvent::Removed(r"D:\Pics\a.png".into()),
                WatchEvent::Modified(r"D:\Pics\B.png".into()),
            ],
        }]
    } else {
        fs.emit(
            r"D:\Pics",
            vec![
                WatchEvent::Renamed {
                    old_path: r"D:\Pics\a.png".into(),
                    new_path: r"D:\Pics\b.png".into(),
                },
                WatchEvent::Removed(r"D:\Pics\b.png".into()),
                WatchEvent::Renamed {
                    old_path: r"D:\Pics\b.png".into(),
                    new_path: r"D:\Pics\B.png".into(),
                },
            ],
        );
        wait_batches(&coord)
    };
    coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 501)?;
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![a_id]);
    assert_eq!(doc.state().items[&a_id].display_name, "B.png");
    assert_eq!(doc.state().items[&a_id].metadata.added_epoch_secs, 500);
    assert_eq!(doc.state().items[&a_id].metadata.usage_count, 9);
    assert_eq!(
        doc.state().items[&a_id].availability,
        ItemAvailability::Available
    );
    coord.stop();
    Ok(())
}
