use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn classify_entry_kind_maps_directories_shortcuts_apps_and_files() {
    assert_eq!(
        classify_entry_kind("png", true),
        (ItemKind::Directory, "folder".to_owned())
    );
    assert_eq!(
        classify_entry_kind(".LNK", false),
        (ItemKind::Shortcut, "lnk".to_owned())
    );
    assert_eq!(
        classify_entry_kind("ps1", false),
        (ItemKind::Application, "ps1".to_owned())
    );
    assert_eq!(
        classify_entry_kind("PNG", false),
        (ItemKind::File, "png".to_owned())
    );
    assert_eq!(
        classify_entry_kind("", false),
        (ItemKind::File, "file".to_owned())
    );
}

#[test]
fn channel_watch_sink_delivers_batches_and_invokes_wakeup() {
    let (tx, rx) = mpsc::channel();
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_clone = Arc::clone(&wakes);
    let mut sink = ChannelWatchSink::new(
        tx,
        Some(Arc::new(move || {
            wakes_clone.fetch_add(1, Ordering::SeqCst);
        })),
    );

    sink.on_events(Vec::new());
    assert_eq!(wakes.load(Ordering::SeqCst), 0);

    sink.on_events(vec![
        WatchEvent::Created(PathBuf::from(r"C:\Temp\a.txt")),
        WatchEvent::OverflowRescanRequired,
    ]);
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
    assert_eq!(
        rx.recv().expect("event 1"),
        WatchEvent::Created(PathBuf::from(r"C:\Temp\a.txt"))
    );
    assert_eq!(
        rx.recv().expect("event 2"),
        WatchEvent::OverflowRescanRequired
    );
}

#[test]
fn scanned_entry_converts_to_item_observation() {
    let entry = ScannedEntry {
        path: PathBuf::from(r"C:\Users\Demo\Desktop\photo.png"),
        file_name: "photo.png".to_owned(),
        extension: "png".to_owned(),
        source: IconSourceKey::FileId {
            volume_serial: 42,
            file_id: 99,
        },
        kind: ItemKind::File,
        metadata: ItemMetadata {
            size_bytes: 1234,
            item_type: "png".to_owned(),
            ..ItemMetadata::default()
        },
        is_hidden: false,
        is_system: false,
        is_directory: false,
    };
    let obs = entry.to_observation();
    assert_eq!(obs.display_name, "photo.png");
    assert_eq!(obs.kind, ItemKind::File);
    assert_eq!(obs.metadata.size_bytes, 1234);
    assert_eq!(obs.source, entry.source);
}
