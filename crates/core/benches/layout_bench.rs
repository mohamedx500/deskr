//! Criterion benchmarks for `deskr-core` snapping, 1,000-item slot math, and snapshot restore.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use deskr_core::{
    BoxPlacement, DesktopDocument, IconSourceKey, ItemKind, ItemMetadata, ItemObservation, RectDip,
    SnapConfig, ViewMode, compute_item_slots, snap_box_rect,
};

fn build_peers() -> Vec<RectDip> {
    (0..12)
        .map(|i| RectDip {
            x: (i as f32) * 140.0,
            y: ((i % 3) as f32) * 260.0,
            width: 280.0,
            height: 220.0,
        })
        .collect()
}

fn build_1000_item_document() -> Option<(DesktopDocument, deskr_core::SnapshotId)> {
    let mut doc = DesktopDocument::new(20);
    let mut tabs = Vec::with_capacity(5);
    for idx in 0..5 {
        let placement = BoxPlacement {
            monitor_id: "DISPLAY1".into(),
            rect_dip: RectDip {
                x: (idx as f32) * 320.0,
                y: 24.0,
                width: 300.0,
                height: 400.0,
            },
            z_order: idx,
            frozen: false,
            rolled_up: false,
            visible: true,
            ..BoxPlacement::default()
        };
        let (_, tab_id) = doc
            .create_box(&format!("Box{idx}"), "Main", placement)
            .ok()?;
        tabs.push(tab_id);
    }
    for i in 0..1000u128 {
        let tab_id = tabs[(i as usize) % tabs.len()];
        let obs = ItemObservation {
            source: IconSourceKey::FileId {
                volume_serial: 1,
                file_id: i + 1,
            },
            path: format!(r"C:\Desktop\item_{i}.txt"),
            display_name: format!("item_{i}.txt"),
            kind: ItemKind::File,
            metadata: ItemMetadata::default(),
        };
        doc.add_item(tab_id, obs, 100).ok()?;
    }
    let snap_id = doc.create_named_snapshot("bench", 200).ok()?;
    Some((doc, snap_id))
}

fn bench_core_layout(c: &mut Criterion) {
    let work_area = RectDip {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1032.0,
    };
    let peers = build_peers();
    let cfg = SnapConfig::default();
    let candidate = RectDip {
        x: 423.0,
        y: 263.0,
        width: 311.0,
        height: 243.0,
    };

    c.bench_function("snap_box_rect_12_peers", |b| {
        b.iter(|| {
            black_box(snap_box_rect(
                black_box(candidate),
                black_box(work_area),
                black_box(&peers),
                black_box(&cfg),
            ))
        });
    });

    let content = RectDip {
        x: 12.0,
        y: 40.0,
        width: 420.0,
        height: 360.0,
    };
    let view = ViewMode::default();
    c.bench_function("compute_item_slots_1000", |b| {
        b.iter(|| {
            black_box(compute_item_slots(
                black_box(content),
                black_box(1000),
                black_box(&view),
                black_box(180.0),
                black_box(false),
            ))
        });
    });

    if let Some((doc, snap_id)) = build_1000_item_document() {
        c.bench_function("snapshot_restore_1000_items", |b| {
            b.iter(|| {
                let mut cloned = doc.clone();
                let _ = cloned.restore_snapshot(black_box(snap_id), black_box(300));
                black_box(cloned)
            });
        });
    }
}

criterion_group!(benches, bench_core_layout);
criterion_main!(benches);
