use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use deskr_core::config::BoxesConfig;
use deskr_core::{DesktopDocument, ItemAvailability, TabId};
use deskr_features::watcher_coalescer::{BurstCoalescer, coalesce_single_event};
use deskr_platform::WatchEvent;

use super::common::{MockFs, test_placement as placement, wait_batches};
use super::mock_flow;

pub fn run_burst_coalescer_edge_sequences() {
    verify_case_rename_coalescing();
    verify_swap_delete_coalescing();
}

fn coalesce_seq(events: Vec<WatchEvent>) -> Vec<WatchEvent> {
    let mut c = BurstCoalescer::default();
    for ev in events {
        c.push(ev);
    }
    c.into_events()
}

fn verify_case_rename_coalescing() {
    let (a, upper_a) = (
        PathBuf::from(r"D:\Pics\a.png"),
        PathBuf::from(r"D:\Pics\A.png"),
    );
    let (b, upper_b) = (
        PathBuf::from(r"D:\Pics\b.png"),
        PathBuf::from(r"D:\Pics\B.png"),
    );

    let out1 = coalesce_seq(vec![
        WatchEvent::Created(a.clone()),
        WatchEvent::Removed(a.clone()),
        WatchEvent::Renamed {
            old_path: a.clone(),
            new_path: upper_a.clone(),
        },
    ]);
    assert_eq!(out1, vec![WatchEvent::Created(upper_a)]);

    let out2 = coalesce_seq(vec![
        WatchEvent::Renamed {
            old_path: a.clone(),
            new_path: b.clone(),
        },
        WatchEvent::Removed(b.clone()),
        WatchEvent::Renamed {
            old_path: b.clone(),
            new_path: upper_b.clone(),
        },
    ]);
    assert_eq!(
        out2,
        vec![WatchEvent::Renamed {
            old_path: a.clone(),
            new_path: upper_b
        }]
    );

    let out3 = coalesce_seq(vec![
        WatchEvent::Renamed {
            old_path: a.clone(),
            new_path: b.clone(),
        },
        WatchEvent::Removed(b.clone()),
        WatchEvent::Renamed {
            old_path: b,
            new_path: a.clone(),
        },
    ]);
    assert_eq!(out3, vec![WatchEvent::Modified(a)]);
}

fn verify_swap_delete_coalescing() {
    let (a, b, tmp) = (
        PathBuf::from(r"D:\Pics\a.png"),
        PathBuf::from(r"D:\Pics\b.png"),
        PathBuf::from(r"D:\Pics\tmp.png"),
    );
    let swap_del = [
        WatchEvent::Renamed {
            old_path: a.clone(),
            new_path: tmp.clone(),
        },
        WatchEvent::Renamed {
            old_path: b.clone(),
            new_path: a.clone(),
        },
        WatchEvent::Renamed {
            old_path: tmp,
            new_path: b.clone(),
        },
        WatchEvent::Removed(a.clone()),
    ];
    let mut c4 = BurstCoalescer::default();
    let mut stateless = Vec::new();
    for ev in swap_del {
        c4.push(ev.clone());
        coalesce_single_event(&mut stateless, ev);
    }
    let expected = vec![
        WatchEvent::Removed(b.clone()),
        WatchEvent::Renamed {
            old_path: a,
            new_path: b,
        },
    ];
    assert_eq!(c4.into_events(), expected);
    assert_eq!(stateless, expected);
}

pub fn run_desktop_path_fallback_rename() -> Result<(), Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_path_file(r"C:\Users\Demo\Desktop\old.txt", 40, 10);
    let mut doc = DesktopDocument::new(8);
    let _ = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let cfg = BoxesConfig::default();
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 100)?;
    let old_id = doc.state().boxes[1].tabs[0].item_ids[0];

    fs.remove_file(r"C:\Users\Demo\Desktop\old.txt");
    fs.put_path_file(r"C:\Users\Demo\Desktop\new.txt", 40, 20);
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![WatchEvent::Renamed {
            old_path: r"C:\Users\Demo\Desktop\old.txt".into(),
            new_path: r"C:\Users\Demo\Desktop\new.txt".into(),
        }],
    );
    let batches = wait_batches(&coord);
    let rep = coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 110)?;
    assert!(rep.changed);
    let new_id = *doc.state().boxes[1].tabs[0]
        .item_ids
        .iter()
        .find(|&&id| id != old_id)
        .ok_or("missing new_id")?;
    assert!(matches!(
        doc.state().items[&old_id].availability,
        ItemAvailability::Missing { .. }
    ));
    assert_eq!(
        doc.state().items[&new_id].availability,
        ItemAvailability::Available
    );
    assert_eq!(doc.state().items[&new_id].display_name, "new.txt");
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

pub fn run_removed_then_created_and_transient_create_case_rename()
-> Result<(), Box<dyn std::error::Error>> {
    let fs = Arc::new(MockFs::new(r"C:\Users\Demo\Desktop", None));
    fs.put_file(r"D:\Pics\x.png", 801, 10, 10);
    fs.put_file(r"C:\Users\Demo\Desktop\dx.txt", 851, 10, 10);
    let mut doc = DesktopDocument::new(8);
    let media = doc.build_canonical_media_portal_demo(r"D:\Pics", r"D:\Vids", placement())?;
    let cfg = BoxesConfig::default();
    let mut coord = mock_flow::spawn_pics_portal_coord(&fs, &doc)?;
    coord.reconcile_initial(&mut doc, &cfg, None, Duration::from_secs(1), 200)?;
    let (old_p, old_d) = (
        doc.state().boxes[0].tabs[0].item_ids[0],
        doc.state().boxes[1].tabs[0].item_ids[0],
    );

    emit_replace_and_transient(&fs);
    let batches = wait_batches(&coord);
    coord.apply_batches(&batches, &mut doc, &cfg, None, Duration::from_secs(2), 210)?;
    let p_ids = &doc.state().boxes[0].tabs[0].item_ids;
    assert_eq!(p_ids.len(), 2);
    assert!(!p_ids.contains(&old_p) && !doc.state().items.contains_key(&old_p));
    assert_eq!(
        portal_names(&doc, media.pictures_tab),
        vec!["FRESH.png", "x.png"]
    );
    assert!(matches!(
        doc.state().items[&old_d].availability,
        ItemAvailability::Missing { .. }
    ));
    let new_d = *doc.state().boxes[1].tabs[0]
        .item_ids
        .iter()
        .find(|&&id| id != old_d)
        .ok_or("missing new_d")?;
    assert_eq!(
        doc.state().items[&new_d].availability,
        ItemAvailability::Available
    );
    assert!(doc.state().validate_invariants().is_ok());
    coord.stop();
    Ok(())
}

fn emit_replace_and_transient(fs: &MockFs) {
    fs.put_file(r"D:\Pics\x.png", 802, 20, 20);
    fs.put_file(r"C:\Users\Demo\Desktop\dx.txt", 852, 20, 20);
    fs.put_file(r"D:\Pics\FRESH.png", 803, 30, 30);
    fs.emit(
        r"D:\Pics",
        vec![
            WatchEvent::Removed(r"D:\Pics\x.png".into()),
            WatchEvent::Created(r"D:\Pics\x.png".into()),
            WatchEvent::Created(r"D:\Pics\fresh.png".into()),
            WatchEvent::Removed(r"D:\Pics\fresh.png".into()),
            WatchEvent::Renamed {
                old_path: r"D:\Pics\fresh.png".into(),
                new_path: r"D:\Pics\FRESH.png".into(),
            },
        ],
    );
    fs.emit(
        r"C:\Users\Demo\Desktop",
        vec![
            WatchEvent::Removed(r"C:\Users\Demo\Desktop\dx.txt".into()),
            WatchEvent::Created(r"C:\Users\Demo\Desktop\dx.txt".into()),
        ],
    );
}

fn portal_names(doc: &DesktopDocument, tab_id: TabId) -> Vec<String> {
    doc.state()
        .boxes
        .iter()
        .flat_map(|b| b.tabs.iter())
        .find(|t| t.id == tab_id)
        .map(|t| {
            t.item_ids
                .iter()
                .map(|id| doc.state().items[id].display_name.clone())
                .collect()
        })
        .unwrap_or_default()
}
