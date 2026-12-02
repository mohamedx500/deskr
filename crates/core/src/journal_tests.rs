use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static DIR_SEQ: AtomicU64 = AtomicU64::new(1);

fn scratch_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "deskr_core_{label}_{}_{seq}_{nanos}",
        std::process::id()
    ))
}

fn sample_dirty_journal() -> StateJournal {
    let mut journal = StateJournal::new(99, 4242, 1_700_000_000);
    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    journal
}

#[test]
fn missing_journal_returns_none_and_recovery_missing() {
    let dir = scratch_dir("missing");
    let path = dir.join("journal.json");
    assert_eq!(StateJournal::load(&path), Ok(None));
    assert_eq!(
        StateJournal::load_with_recovery(&path),
        Ok(JournalRecovery::Missing)
    );
}

#[test]
fn save_atomic_writes_primary_and_bak_and_overwrites_cleanly() {
    let dir = scratch_dir("roundtrip");
    let path = dir.join("nested").join("journal.json");

    let mut journal = sample_dirty_journal();
    assert!(journal.save_atomic(&path).is_ok());
    assert_eq!(StateJournal::load(&path), Ok(Some(journal.clone())));
    assert_eq!(
        StateJournal::load(&StateJournal::backup_sibling_path(&path)),
        Ok(Some(journal.clone()))
    );

    journal.clean_exit = true;
    assert!(journal.save_atomic(&path).is_ok());
    assert_eq!(StateJournal::load(&path), Ok(Some(journal.clone())));
    assert_eq!(
        StateJournal::load(&StateJournal::backup_sibling_path(&path)),
        Ok(Some(journal))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn needs_recovery_tracks_clean_exit_and_modified_flag() {
    let mut journal = StateJournal::new(1, 100, 10);
    assert!(!journal.needs_recovery());

    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: false,
    });
    assert!(!journal.needs_recovery());

    if let Some(icons) = journal.desktop_icons.as_mut() {
        icons.modified_by_deskr = true;
    }
    assert!(journal.needs_recovery());

    journal.clean_exit = true;
    assert!(!journal.needs_recovery());
}

#[test]
fn portable_flag_redirects_journal_path() {
    let dir = scratch_dir("portable");
    assert!(fs::create_dir_all(&dir).is_ok());
    assert!(fs::write(dir.join("portable.flag"), b"").is_ok());
    let local_app_data = dir.join("local");
    let resolved = default_journal_path(Some(&dir), Some(&local_app_data));
    assert_eq!(resolved, dir.join("data").join("journal.json"));

    let _ = fs::remove_file(dir.join("portable.flag"));
    let non_portable = default_journal_path(Some(&dir), Some(&local_app_data));
    assert_eq!(
        non_portable,
        local_app_data.join("deskr").join("journal.json")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_strips_utf8_bom_and_rejects_unsupported_schema_version() {
    let dir = scratch_dir("bom_ver");
    assert!(fs::create_dir_all(&dir).is_ok());
    let path = dir.join("journal.json");

    let journal = sample_dirty_journal();
    let json = serde_json::to_vec_pretty(&journal);
    assert!(json.is_ok());
    let Ok(json_bytes) = json else { return };
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.extend_from_slice(&json_bytes);
    assert!(fs::write(&path, &with_bom).is_ok());

    assert_eq!(StateJournal::load(&path), Ok(Some(journal)));

    let mut bad_ver = sample_dirty_journal();
    bad_ver.schema_version = 999;
    let bad_bytes = serde_json::to_vec(&bad_ver);
    assert!(bad_bytes.is_ok());
    if let Ok(bytes) = bad_bytes {
        assert!(fs::write(&path, bytes).is_ok());
    }
    assert!(StateJournal::load(&path).is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn load_with_recovery_recovers_from_bak_and_quarantines_corrupt_files() {
    let dir = scratch_dir("recovery");
    assert!(fs::create_dir_all(&dir).is_ok());
    let path = dir.join("journal.json");
    let expected = sample_dirty_journal();
    assert!(expected.save_atomic(&path).is_ok());

    // Corrupt primary with truncated JSON -> recovers from .bak and heals primary.
    assert!(fs::write(&path, b"{ truncated").is_ok());
    let recovered = StateJournal::load_with_recovery(&path);
    assert!(matches!(
        recovered,
        Ok(JournalRecovery::RecoveredFromBackup {
            ref journal,
            quarantined_primary: Some(ref q),
        }) if journal == &expected && q.is_file()
    ));
    assert_eq!(StateJournal::load(&path), Ok(Some(expected)));

    // 0-byte primary + unsupported schema_version .bak -> quarantines both.
    assert!(fs::write(&path, b"").is_ok());
    let bak = StateJournal::backup_sibling_path(&path);
    assert!(fs::write(&bak, br#"{"schema_version":999}"#).is_ok());
    let quarantined = StateJournal::load_with_recovery(&path);
    assert!(matches!(
        quarantined,
        Ok(JournalRecovery::CorruptQuarantined { ref quarantined_paths })
            if quarantined_paths.len() == 2
    ));
    assert!(!path.exists());
    assert!(!bak.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deserializes_legacy_journal_without_recovered_by_guard_field() {
    let dir = scratch_dir("legacy_v1");
    assert!(fs::create_dir_all(&dir).is_ok());
    let path = dir.join("journal.json");
    let legacy = r#"{
        "schema_version": 1,
        "session_id": 42,
        "host_pid": 1234,
        "started_at_epoch_secs": 1700000000,
        "clean_exit": false,
        "desktop_icons": null
    }"#;
    assert!(fs::write(&path, legacy).is_ok());
    let loaded = StateJournal::load(&path);
    assert!(matches!(loaded, Ok(Some(_))));
    if let Ok(Some(parsed)) = loaded {
        assert_eq!(parsed.schema_version, StateJournal::SCHEMA_VERSION);
        assert_eq!(parsed.generation, 1);
        assert_eq!(parsed.phase, JournalPhase::Active);
        assert!(!parsed.recovered_by_guard);
        assert_eq!(parsed.session_id, 42);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn generation_monotonic_and_recovery_actor_tracking() {
    let mut journal = sample_dirty_journal();
    assert_eq!(journal.generation, 1);
    journal.bump_generation(1_700_000_010);
    assert_eq!(journal.generation, 2);
    assert_eq!(journal.updated_at_epoch_secs, 1_700_000_010);

    journal.mark_recovered(RecoveryActor::StartupSelfHeal, 1_700_000_020);
    assert_eq!(journal.generation, 3);
    assert!(journal.clean_exit);
    assert_eq!(journal.phase, JournalPhase::CleanExit);
    assert_eq!(journal.recovery_actor, Some(RecoveryActor::StartupSelfHeal));
    assert!(!journal.recovered_by_guard);

    journal.mark_recovered(RecoveryActor::Guard, 1_700_000_030);
    assert_eq!(journal.generation, 4);
    assert!(journal.recovered_by_guard);
    assert_eq!(journal.recovery_actor, Some(RecoveryActor::Guard));
}

#[test]
fn should_restore_desktop_icons_respects_manual_user_hide_change() {
    let snap = DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    };
    assert!(should_restore_desktop_icons(&snap, Some(0), false));
    // User manually toggled "Show desktop icons" OFF in Explorer -> must NOT overwrite!
    assert!(!should_restore_desktop_icons(&snap, Some(1), false));
    assert!(!should_restore_desktop_icons(&snap, Some(0), true));
    // If Deskr never modified visibility, restore is a no-op.
    let unmodified = DesktopIconSnapshot {
        modified_by_deskr: false,
        ..snap
    };
    assert!(!should_restore_desktop_icons(&unmodified, Some(0), false));
}

#[test]
fn should_guard_replay_fences_by_pid_session_and_clean_state() {
    let mut journal = sample_dirty_journal();
    assert!(should_guard_replay(&journal, Some(4242), Some(99)));
    assert!(!should_guard_replay(&journal, Some(9999), Some(99)));
    assert!(!should_guard_replay(&journal, Some(4242), Some(100)));
    journal.mark_recovered(RecoveryActor::Guard, 1_700_000_050);
    assert!(!should_guard_replay(&journal, Some(4242), Some(99)));
}
