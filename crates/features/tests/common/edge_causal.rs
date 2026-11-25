use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{DesktopDocument, ItemAvailability};
use deskr_features::watcher_coalescer::{BurstCoalescer, CoalescedWatchBatch, WatchId};
use deskr_platform::WatchEvent;

use super::common::{MockFs, first_tab_names, test_placement as placement, wait_batches};
use super::mock_flow;

fn coalesce_seq(events: Vec<WatchEvent>) -> Vec<WatchEvent> {
    let mut c = BurstCoalescer::default();
    for ev in events {
        c.push(ev);
    }
    c.into_events()
}

fn p(name: &str) -> PathBuf {
    PathBuf::from(format!(r"D:\Pics\{name}"))
}

fn ren(from: &str, to: &str) -> WatchEvent {
    WatchEvent::Renamed {
        old_path: p(from),
        new_path: p(to),
    }
}

pub fn run_burst_coalescer_causal_variants() {
    assert_eq!(
        coalesce_seq(vec![
            ren("a.png", "b.png"),
            ren("c.png", "a.png"),
            WatchEvent::Removed(p("b.png")),
            ren("b.png", "B.png"),
        ]),
        vec![ren("a.png", "B.png"), ren("c.png", "a.png")]
    );
    assert_eq!(
        coalesce_seq(vec![
            ren("x.txt", "tmp.txt"),
            ren("y.txt", "x.txt"),
            ren("tmp.txt", "y.txt"),
            WatchEvent::Removed(p("y.txt")),
            ren("y.txt", "Y.txt"),
        ]),
        vec![ren("x.txt", "Y.txt"), ren("y.txt", "x.txt")]
    );
    assert_eq!(
        coalesce_seq(vec![
            ren("x.txt", "tmp.txt"),
            ren("y.txt", "x.txt"),
            ren("tmp.txt", "y.txt"),
            WatchEvent::Removed(p("x.txt")),
            ren("x.txt", "X.txt"),
        ]),
        vec![ren("x.txt", "y.txt"), ren("y.txt", "X.txt")]
    );
    assert_eq!(
        coalesce_seq(vec![
            ren("x.txt", "tmp.txt"),
            ren("y.txt", "x.txt"),
            ren("tmp.txt", "y.txt"),
            WatchEvent::Removed(p("y.txt")),
            ren("y.txt", "Y.txt"),
            WatchEvent::Removed(p("x.txt")),
        ]),
        vec![WatchEvent::Removed(p("y.txt")), ren("x.txt", "Y.txt")]
    );
    run_rotation_and_multi_round_coalesce_checks();
}

fn run_rotation_and_multi_round_coalesce_checks() {
    assert_eq!(
        coalesce_seq(vec![
            ren("a.png", "tmp.png"),
            ren("c.png", "a.png"),
            ren("b.png", "c.png"),
            ren("tmp.png", "b.png"),
            WatchEvent::Removed(p("a.png")),
        ]),
        vec![
            ren("a.png", "b.png"),
            WatchEvent::Removed(p("c.png")),
            ren("b.png", "c.png"),
        ]
    );
    assert_eq!(
        coalesce_seq(vec![
            ren("a.png", "tmp.png"),
            ren("c.png", "a.png"),
            ren("b.png", "c.png"),
            ren("tmp.png", "b.png"),
            WatchEvent::Removed(p("b.png")),
            ren("b.png", "B.png"),
        ]),
        vec![
            ren("a.png", "B.png"),
            ren("c.png", "a.png"),
            ren("b.png", "c.png"),
        ]
    );
    assert_eq!(
        coalesce_seq(vec![
            ren("a.png", "b.png"),
            WatchEvent::Removed(p("b.png")),
            ren("c.png", "b.png"),
            WatchEvent::Removed(p("b.png")),
            ren("b.png", "B.png"),
        ]),
        vec![WatchEvent::Removed(p("a.png")), ren("c.png", "B.png")]
    );
}

pub fn run_mock_vacated_slot_refill_then_case_rename() -> Result<(), Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\a.png", 901, 100, 10);
    fs.put_file(r"D:\Pics\c.png", 903, 100, 10);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let cfg = BoxesConfig::default();
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 600)?;
    let (pa, pc) = (
        doc.state().boxes[0].tabs[0].item_ids[0],
        doc.state().boxes[0].tabs[0].item_ids[1],
    );

    fs.remove_file(r"D:\Pics\c.png");
    fs.put_file(r"D:\Pics\a.png", 903, 100, 20);
    fs.put_file(r"D:\Pics\B.png", 901, 100, 20);
    fs.emit(
        r"D:\Pics",
        vec![
            ren("a.png", "b.png"),
            ren("c.png", "a.png"),
            WatchEvent::Removed(p("b.png")),
            ren("b.png", "B.png"),
        ],
    );
    let batches = wait_batches(&coord);
    coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 610)?;
    assert_eq!(first_tab_names(&doc), vec!["a.png", "B.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![pc, pa]);
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_mock_swap_plus_case_rename() -> Result<(), Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"C:\Users\Demo\Desktop\x.txt", 911, 10, 10);
    fs.put_file(r"C:\Users\Demo\Desktop\y.txt", 912, 20, 20);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let cfg = BoxesConfig::default();
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 700)?;
    let dx = doc.state().boxes[1].tabs[0].item_ids[0];
    let dy = doc.state().boxes[1].tabs[0].item_ids[1];

    fs.put_file(r"C:\Users\Demo\Desktop\x.txt", 912, 20, 30);
    fs.remove_file(r"C:\Users\Demo\Desktop\y.txt");
    fs.put_file(r"C:\Users\Demo\Desktop\Y.txt", 911, 10, 30);
    let d = |name: &str| PathBuf::from(format!(r"C:\Users\Demo\Desktop\{name}"));
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![
            WatchEvent::Renamed {
                old_path: d("x.txt"),
                new_path: d("tmp.txt"),
            },
            WatchEvent::Renamed {
                old_path: d("y.txt"),
                new_path: d("x.txt"),
            },
            WatchEvent::Renamed {
                old_path: d("tmp.txt"),
                new_path: d("y.txt"),
            },
            WatchEvent::Removed(d("y.txt")),
            WatchEvent::Renamed {
                old_path: d("y.txt"),
                new_path: d("Y.txt"),
            },
        ],
    );
    let batches = wait_batches(&coord);
    coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 710)?;
    assert_eq!(doc.state().items[&dx].display_name, "Y.txt");
    assert_eq!(doc.state().items[&dy].display_name, "x.txt");
    assert_eq!(
        doc.state().items[&dx].availability,
        ItemAvailability::Available
    );
    assert_eq!(
        doc.state().items[&dy].availability,
        ItemAvailability::Available
    );
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_direct_uncoalesced_reverse_swap_delete() -> Result<(), Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\a.png", 921, 100, 10);
    fs.put_file(r"D:\Pics\b.png", 922, 200, 20);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let cfg = BoxesConfig::default();
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 800)?;
    let (pa, pb) = (
        doc.state().boxes[0].tabs[0].item_ids[0],
        doc.state().boxes[0].tabs[0].item_ids[1],
    );

    fs.put_file(r"D:\Pics\a.png", 922, 200, 30);
    fs.remove_file(r"D:\Pics\b.png");
    let batches = vec![CoalescedWatchBatch {
        watch_id: WatchId(2),
        root: r"D:\Pics".into(),
        needs_full_rescan: false,
        events: vec![
            ren("a.png", "b.png"),
            ren("b.png", "a.png"),
            WatchEvent::Removed(p("b.png")),
        ],
    }];
    coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 810)?;
    assert_eq!(first_tab_names(&doc), vec!["a.png"]);
    assert_eq!(doc.state().boxes[0].tabs[0].item_ids, vec![pb]);
    assert!(!doc.state().items.contains_key(&pa));
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}
