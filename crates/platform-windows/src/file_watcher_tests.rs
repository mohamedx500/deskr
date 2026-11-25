use std::fs::{self, File};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Condvar, Mutex,
    mpsc::{self, Receiver},
};
use std::time::{Duration, Instant};

use deskr_platform::{
    ChannelWatchSink, DirectoryScanner, FileWatcher, KnownFolder, ScanOptions, WatchConfig,
    WatchEvent, WatchEventSink,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, SetFileAttributesW,
};
use windows::core::PCWSTR;

use super::{ArmResult, WindowsFileWatcher, classify_read_changes_result};
use crate::filesystem::WindowsFilesystem;

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "deskr_m1_2_{prefix}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create isolated temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn recv_until<F>(rx: &Receiver<WatchEvent>, timeout: Duration, mut pred: F) -> bool
where
    F: FnMut(&WatchEvent) -> bool,
{
    let deadline = Instant::now() + timeout;
    while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(rem) {
            Ok(ev) if pred(&ev) => return true,
            Ok(_) => continue,
            Err(_) => return false,
        }
    }
    false
}

#[test]
fn file_watcher_detects_create_modify_rename_delete_and_stops_promptly() {
    let dir = TempDirGuard::new("crud");
    let (tx, rx) = mpsc::channel();
    let watcher = WindowsFileWatcher::new();
    let handle = watcher
        .watch(
            WatchConfig {
                root: dir.path.clone(),
                recursive: false,
            },
            Box::new(ChannelWatchSink::new(tx, None)),
        )
        .expect("start watcher");

    let file_a = dir.path.join("alpha.txt");
    let file_b = dir.path.join("beta.txt");
    {
        let mut f = File::create(&file_a).expect("create alpha");
        f.write_all(b"hello").expect("write alpha");
    }
    assert!(recv_until(&rx, Duration::from_secs(3), |ev| {
        matches!(ev, WatchEvent::Created(p) if p == &file_a)
    }));

    fs::write(&file_a, b"updated content").expect("modify alpha");
    assert!(recv_until(&rx, Duration::from_secs(3), |ev| {
        matches!(ev, WatchEvent::Modified(p) if p == &file_a)
    }));

    fs::rename(&file_a, &file_b).expect("rename alpha -> beta");
    assert!(recv_until(&rx, Duration::from_secs(3), |ev| {
        matches!(ev, WatchEvent::Renamed { old_path, new_path } if old_path == &file_a && new_path == &file_b)
    }));

    fs::remove_file(&file_b).expect("remove beta");
    assert!(recv_until(&rx, Duration::from_secs(3), |ev| {
        matches!(ev, WatchEvent::Removed(p) if p == &file_b)
    }));

    let started = Instant::now();
    handle.stop().expect("stop watcher");
    assert!(started.elapsed() < Duration::from_millis(250));
}

#[test]
fn file_watcher_respects_recursive_flag_and_idle_zero_wakeups() {
    let dir = TempDirGuard::new("recursive");
    let sub = dir.path.join("sub");
    fs::create_dir(&sub).expect("create sub");

    // Idle zero-wakeup check on non-recursive watch.
    let (tx_nr, rx_nr) = mpsc::channel();
    let watcher = WindowsFileWatcher::new();
    let handle_nr = watcher
        .watch_with_handle(
            WatchConfig {
                root: dir.path.clone(),
                recursive: false,
            },
            Box::new(ChannelWatchSink::new(tx_nr, None)),
        )
        .expect("watch non-recursive");

    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(handle_nr.io_wakeup_count(), 0);
    assert!(rx_nr.try_recv().is_err());

    let sub_file = sub.join("nested.txt");
    fs::write(&sub_file, b"ignored").expect("write nested");
    std::thread::sleep(Duration::from_millis(150));
    assert!(!recv_until(&rx_nr, Duration::from_millis(50), |ev| {
        matches!(ev, WatchEvent::Created(p) if p == &sub_file)
    }));
    drop(handle_nr);

    // Recursive watch receives subdirectory events.
    let (tx_r, rx_r) = mpsc::channel();
    let handle_r = watcher
        .watch(
            WatchConfig {
                root: dir.path.clone(),
                recursive: true,
            },
            Box::new(ChannelWatchSink::new(tx_r, None)),
        )
        .expect("watch recursive");
    let sub_file2 = sub.join("nested2.txt");
    fs::write(&sub_file2, b"seen").expect("write nested2");
    assert!(recv_until(&rx_r, Duration::from_secs(3), |ev| {
        matches!(ev, WatchEvent::Created(p) if p == &sub_file2)
    }));
    handle_r.stop().expect("stop recursive");
}

struct GatedFirstBatchSink {
    tx: mpsc::Sender<WatchEvent>,
    gate: Arc<(Mutex<bool>, Condvar)>,
    paused_once: bool,
}

impl WatchEventSink for GatedFirstBatchSink {
    fn on_events(&mut self, events: Vec<WatchEvent>) {
        if !self.paused_once {
            self.paused_once = true;
            let (lock, cvar) = &*self.gate;
            let mut released = lock.lock().expect("gate lock");
            while !*released {
                released = cvar.wait(released).expect("gate wait");
            }
        }
        for ev in events {
            let _ = self.tx.send(ev);
        }
    }
}

#[test]
fn file_watcher_emits_overflow_on_burst() {
    let dir = TempDirGuard::new("overflow");
    let (tx, rx) = mpsc::channel();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let handle = WindowsFileWatcher::with_buffer_bytes(512)
        .watch(
            WatchConfig {
                root: dir.path.clone(),
                recursive: false,
            },
            Box::new(GatedFirstBatchSink {
                tx,
                gate: Arc::clone(&gate),
                paused_once: false,
            }),
        )
        .expect("watch small buffer");

    fs::write(dir.path.join("trigger.txt"), b"x").expect("trigger");
    std::thread::sleep(Duration::from_millis(30));
    for idx in 0..220 {
        let p = dir
            .path
            .join(format!("burst_{idx:03}_long_filename_to_fill_buffer.txt"));
        let _ = fs::write(p, b"x");
    }
    {
        let (lock, cvar) = &*gate;
        *lock.lock().expect("unlock gate") = true;
        cvar.notify_all();
    }
    assert!(recv_until(&rx, Duration::from_secs(3), |ev| {
        matches!(ev, WatchEvent::OverflowRescanRequired)
    }));
    handle.stop().expect("stop overflow");
}

#[test]
fn file_watcher_rejects_missing_and_stops_on_deleted_root() {
    let missing = std::env::temp_dir().join("deskr_m1_2_nonexistent_dir_xyz");
    let (tx_err, _rx_err) = mpsc::channel();
    assert!(
        WindowsFileWatcher::new()
            .watch(
                WatchConfig {
                    root: missing,
                    recursive: false,
                },
                Box::new(ChannelWatchSink::new(tx_err, None)),
            )
            .is_err()
    );

    let del_dir = TempDirGuard::new("deleted_root");
    let del_path = del_dir.path.clone();
    let (tx_del, _rx_del) = mpsc::channel();
    let handle_del = WindowsFileWatcher::new()
        .watch(
            WatchConfig {
                root: del_path,
                recursive: false,
            },
            Box::new(ChannelWatchSink::new(tx_del, None)),
        )
        .expect("watch del_dir");
    drop(del_dir);
    handle_del.stop().expect("stop after root removed");
}

#[test]
fn windows_filesystem_resolves_known_folders_and_filters_hidden_system() {
    let fs_impl = WindowsFilesystem;
    let folders = fs_impl.desktop_folders().expect("desktop folders");
    assert!(folders.user_desktop.is_dir());
    let pics = fs_impl.known_folder(KnownFolder::Pictures);
    let vids = fs_impl.known_folder(KnownFolder::Videos);
    assert!(pics.is_ok() || vids.is_ok());

    let dir = TempDirGuard::new("scan");
    let visible = dir.path.join("visible.png");
    let hidden = dir.path.join("desktop.ini");
    fs::write(&visible, b"png").expect("write visible");
    fs::write(&hidden, b"ini").expect("write hidden");
    set_hidden_system(&hidden);

    let default_entries = fs_impl
        .scan_directory(&dir.path, ScanOptions::default())
        .expect("scan default");
    assert_eq!(default_entries.len(), 1);
    assert_eq!(default_entries[0].file_name, "visible.png");
    assert_eq!(default_entries[0].extension, "png");

    let all_entries = fs_impl
        .scan_directory(
            &dir.path,
            ScanOptions {
                recursive: false,
                include_hidden: true,
                include_system: true,
            },
        )
        .expect("scan all");
    assert_eq!(all_entries.len(), 2);

    assert!(
        fs_impl
            .inspect_entry(&dir.path.join("missing.txt"), ScanOptions::default())
            .expect("inspect missing")
            .is_none()
    );
}

fn set_hidden_system(path: &Path) {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is null-terminated UTF-16 pointing to an isolated test file.
    unsafe {
        SetFileAttributesW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
        )
        .expect("set hidden/system attributes");
    }
}

#[test]
fn classify_read_changes_result_distinguishes_sync_overflow_from_armed() {
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_IO_PENDING, ERROR_NOTIFY_ENUM_DIR,
    };
    use windows::core::Error;

    assert_eq!(classify_read_changes_result(&Ok(())), ArmResult::Armed);
    assert_eq!(
        classify_read_changes_result(&Err(Error::from(ERROR_IO_PENDING))),
        ArmResult::Armed
    );
    assert_eq!(
        classify_read_changes_result(&Err(Error::from(ERROR_NOTIFY_ENUM_DIR))),
        ArmResult::OverflowRetry
    );
    assert_eq!(
        classify_read_changes_result(&Err(Error::from(ERROR_ACCESS_DENIED))),
        ArmResult::Failed
    );
}
