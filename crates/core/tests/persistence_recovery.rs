//! Integration tests for `StoragePaths` (`portable.flag`), `StateJournal`, and `ConfigHotReload`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::{
    Config, ConfigHotReload, CoreError, DesktopIconSnapshot, IconHideMechanism, JournalRecovery,
    PORTABLE_FLAG_FILE, StateJournal, StoragePaths,
};

static PERSIST_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_root(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = PERSIST_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "deskr_persist_{label}_{}_{seq}_{nanos}",
        std::process::id()
    ))
}

#[test]
fn portable_flag_redirects_all_paths_and_journal_recovery_uses_lkg_bak() {
    let base = temp_root("portable_lkg");
    let exe_dir = base.join("portable_app");
    let local_app_data = base.join("local_app_data");
    assert!(fs::create_dir_all(&exe_dir).is_ok());
    assert!(fs::write(exe_dir.join(PORTABLE_FLAG_FILE), b"").is_ok());

    let paths = StoragePaths::resolve(Some(&exe_dir), Some(&local_app_data));
    assert!(paths.is_portable);
    assert!(paths.journal_json.starts_with(exe_dir.join("data")));
    assert!(paths.store_db.starts_with(exe_dir.join("data")));
    assert!(paths.config_toml.starts_with(exe_dir.join("data")));

    let mut journal = StateJournal::new(7, 1234, 1_700_000_000);
    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    assert!(journal.save_atomic(&paths.journal_json).is_ok());

    // Truncate primary journal -> recovery restores from .bak and quarantines corrupt primary.
    assert!(fs::write(&paths.journal_json, b"").is_ok());
    let recovery = StateJournal::load_with_recovery(&paths.journal_json).expect("recover");
    assert!(matches!(
        recovery,
        JournalRecovery::RecoveredFromBackup {
            journal: ref loaded,
            quarantined_primary: Some(ref q)
        } if loaded == &journal && q.is_file()
    ));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn config_hot_reload_rejects_bad_schema_and_keeps_valid_state() {
    let default_cfg = Config::default();
    let bytes = default_cfg
        .to_toml_string()
        .expect("serialize")
        .into_bytes();
    let mut reload = ConfigHotReload::new(default_cfg, &bytes);

    let future = b"schema_version = 42\n";
    let err = reload.try_reload_bytes(future).unwrap_err();
    assert!(matches!(
        err,
        CoreError::UnsupportedSchemaVersion {
            kind: "config",
            found: 42,
            expected: 1
        }
    ));
    assert_eq!(reload.current.schema_version, 1);

    let bad_utf8 = [0xFF, 0xFE, 0x00];
    assert!(reload.try_reload_bytes(&bad_utf8).is_err());
    assert_eq!(reload.current.performance.gpu_bitmap_budget, 256);
}
