use std::cell::RefCell;
use std::path::PathBuf;

use deskr_core::{
    Config, CrashHistory, DesktopDocument, DesktopIconSnapshot, IconHideMechanism, JournalRecovery,
    MotionConfig, StateJournal, StoragePaths,
};
use deskr_features::persistence::DebouncedPersistence;
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::{
    CrashHistoryStore, DesktopHost, DesktopIconState, JournalStore, PlatformError,
};

use super::*;

struct MockHost {
    defview_visible: bool,
}

impl DesktopHost for MockHost {
    fn backend_name(&self) -> &'static str {
        "test-host"
    }

    fn register_box_surface(&mut self, _box_id: deskr_core::BoxId) -> Result<(), PlatformError> {
        Ok(())
    }

    fn desktop_icon_state(&self) -> Result<DesktopIconState, PlatformError> {
        Ok(DesktopIconState {
            registry_hide_icons: Some(0),
            shell_hide_icons: false,
            defview_visible: self.defview_visible,
            listview_visible: self.defview_visible,
        })
    }

    fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        self.defview_visible = visible;
        Ok(())
    }
}

struct MockJournalStore<'a> {
    host: RefCell<&'a mut MockHost>,
    saved: RefCell<Option<StateJournal>>,
    corrupt: bool,
}

impl JournalStore for MockJournalStore<'_> {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.saved.borrow().clone())
    }

    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        *self.saved.borrow_mut() = Some(journal.clone());
        Ok(())
    }

    fn mark_clean(&self) -> Result<(), PlatformError> {
        if let Some(ref mut j) = *self.saved.borrow_mut() {
            j.clean_exit = true;
        }
        Ok(())
    }

    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        if self.corrupt {
            return Ok(JournalRecovery::CorruptQuarantined {
                quarantined_paths: vec!["journal.json.corrupt".into()],
            });
        }
        Ok(match self.saved.borrow().clone() {
            Some(j) => JournalRecovery::Loaded(j),
            None => JournalRecovery::Missing,
        })
    }

    fn recover_orphaned_icons(&self) -> Result<(), PlatformError> {
        self.host.borrow_mut().defview_visible = true;
        Ok(())
    }

    fn restore_defaults(&self) -> Result<(), PlatformError> {
        let _ =
            self.restore_for_actor(deskr_core::RecoveryActor::RestoreDefaultsCli, None, None)?;
        Ok(())
    }

    fn restore_for_actor(
        &self,
        actor: deskr_core::RecoveryActor,
        _expected_pid: Option<u32>,
        _expected_session_id: Option<u64>,
    ) -> Result<bool, PlatformError> {
        if let Some(ref mut j) = *self.saved.borrow_mut() {
            if let Some(ref mut icons) = j.desktop_icons
                && icons.modified_by_deskr
                && icons.original_defview_visible
            {
                self.host.borrow_mut().defview_visible = true;
                icons.modified_by_deskr = false;
            }
            j.mark_recovered(actor, 1);
            return Ok(true);
        }
        Ok(false)
    }
}

struct MockCrashStore(RefCell<CrashHistory>);

impl CrashHistoryStore for MockCrashStore {
    fn load_recoverable(&self) -> Result<CrashHistory, PlatformError> {
        Ok(self.0.borrow().clone())
    }

    fn save(&self, history: &CrashHistory) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = history.clone();
        Ok(())
    }
}

#[test]
fn host_run_succeeds_in_dry_run() {
    let mut stub = MockHost {
        defview_visible: true,
    };
    assert!(run(&mut stub, true).is_ok());
}

#[test]
fn startup_self_heal_and_3_crash_safe_mode_trigger() {
    let mut heal_host = MockHost {
        defview_visible: false,
    };
    let mut j = StateJournal::new(1, 99, 1000);
    j.recovered_by_guard = true;
    j.clean_exit = true;
    let store = MockJournalStore {
        host: RefCell::new(&mut heal_host),
        saved: RefCell::new(Some(j)),
        corrupt: false,
    };
    let crashes = MockCrashStore(RefCell::new(CrashHistory::new()));

    let r1 = startup_self_heal_with_crashes(&store, &crashes, 1010, 300, 3).expect("r1");
    assert!(r1.healed && !r1.safe_mode_active && r1.recent_crash_count == 1);

    // Simulate 2 more crashes (dirty journals) within 300s -> Safe Mode engages!
    for (sid, ts) in [(101, 1050), (102, 1100)] {
        let mut dirty = StateJournal::new(sid, 99 + sid as u32, ts);
        dirty.desktop_icons = Some(DesktopIconSnapshot {
            original_registry_hide_icons: Some(0),
            original_f_hide_icons: false,
            original_defview_visible: true,
            original_listview_visible: true,
            mechanism: IconHideMechanism::WindowVisibility,
            modified_by_deskr: true,
        });
        *store.saved.borrow_mut() = Some(dirty);
        let report = startup_self_heal_with_crashes(&store, &crashes, ts, 300, 3).expect("heal");
        if sid == 102 {
            assert!(report.safe_mode_active);
            assert_eq!(report.recent_crash_count, 3);
        }
    }
}

fn sample_host_ctx() -> HostRuntimeContext {
    HostRuntimeContext {
        host_pid: 55,
        safe_mode: true,
        safe_mode_reason: Some("3 crashes".into()),
        recent_crash_count: 3,
        paths: StoragePaths::from_root(PathBuf::from("."), false),
        config: Config::default(),
        motion: MotionConfig::default(),
        doc: DesktopDocument::new(8),
        store: None,
        persistence: DebouncedPersistence::default(),
        desktop_icons_hidden: true,
        boxes_visible: true,
        shutdown_requested: false,
        last_config_error: None,
        last_motion_error: None,
        last_store_notice: None,
        os_build: "Windows Test".into(),
        log_level_handle: None,
        dump_file_count: 0,
        layout_dirty: false,
        rescan_requested: false,
        pending_events: Vec::new(),
        autostart_entry_name: "deskr".into(),
        autostart_command: None,
        autostart_mgr: None,
        frame_wait_hint: FrameWaitHint::default(),
        wallpaper: HostWallpaperRuntime::default(),
        cursors: HostCursorRuntime::default(),
        themes: HostThemeRuntime::default(),
        widgets: crate::widget_sync::HostWidgetRuntime::default(),
        catalog: crate::catalog_sync::HostCatalogRuntime::default(),
    }
}

fn sample_dirty_journal(session_id: u64, pid: u32, ts: u64) -> StateJournal {
    let mut journal = StateJournal::new(session_id, pid, ts);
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
fn ipc_dispatch_handles_safe_mode_diagnostics_and_restore_defaults() {
    let mut mock_host = MockHost {
        defview_visible: false,
    };
    let mut journal = sample_dirty_journal(1, 55, 1000);
    let jstore = MockJournalStore {
        host: RefCell::new(&mut mock_host),
        saved: RefCell::new(Some(journal.clone())),
        corrupt: false,
    };
    let mut ch = CrashHistory::new();
    ch.safe_mode_active = true;
    ch.safe_mode_reason = Some("3 crashes".into());
    let cstore = MockCrashStore(RefCell::new(ch));
    let mut ctx = sample_host_ctx();
    let mut host_only = MockHost {
        defview_visible: false,
    };
    let now = std::time::Duration::from_secs(1);

    let rep = handle_ipc_request(
        &mut ctx,
        IpcRequest::GetDiagnosticReport,
        &mut host_only,
        &jstore,
        &mut journal,
        &cstore,
        now,
        1000,
    );
    assert!(matches!(rep, IpcResponse::DiagnosticReport { .. }));

    let clear = handle_ipc_request(
        &mut ctx,
        IpcRequest::ClearSafeMode,
        &mut host_only,
        &jstore,
        &mut journal,
        &cstore,
        now,
        1000,
    );
    assert_eq!(clear, IpcResponse::Ack);
    assert!(!ctx.safe_mode);

    let rest = handle_ipc_request(
        &mut ctx,
        IpcRequest::RestoreDefaults,
        &mut host_only,
        &jstore,
        &mut journal,
        &cstore,
        now,
        1000,
    );
    assert_eq!(rest, IpcResponse::Ack);
    assert!(!ctx.desktop_icons_hidden);
}

#[test]
fn corrupt_quarantined_same_second_crashes_are_distinct_and_trigger_safe_mode() {
    let mut heal_host = MockHost {
        defview_visible: false,
    };
    let store = MockJournalStore {
        host: RefCell::new(&mut heal_host),
        saved: RefCell::new(None),
        corrupt: true,
    };
    let crashes = MockCrashStore(RefCell::new(CrashHistory::new()));

    for i in 0..3 {
        let rep = startup_self_heal_with_crashes(&store, &crashes, 1_700_000_000, 300, 3)
            .expect("corrupt heal");
        if i == 2 {
            assert!(rep.safe_mode_active);
            assert_eq!(rep.recent_crash_count, 3);
        }
    }
}

#[test]
fn arabic_first_run_preset_syncs_inbox_name_and_requests_rescan() {
    let mut ctx = sample_host_ctx();
    let dir = std::env::temp_dir().join(format!("deskr_ar_preset_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    ctx.paths = StoragePaths::from_root(dir.clone(), true);
    let mut host_only = MockHost {
        defview_visible: true,
    };
    let mut journal_host = MockHost {
        defview_visible: true,
    };
    let jstore = MockJournalStore {
        host: RefCell::new(&mut journal_host),
        saved: RefCell::new(None),
        corrupt: false,
    };
    let mut journal = StateJournal::new(1, 55, 100);
    let cstore = MockCrashStore(RefCell::new(CrashHistory::new()));
    let resp = handle_ipc_request(
        &mut ctx,
        IpcRequest::ApplyFirstRunPreset {
            auto_organize: true,
            theme_mode: deskr_core::ThemeMode::Dark,
            locale: "ar".to_owned(),
        },
        &mut host_only,
        &jstore,
        &mut journal,
        &cstore,
        std::time::Duration::from_secs(1),
        100,
    );
    assert_eq!(resp, IpcResponse::Ack);
    assert_eq!(ctx.config.boxes.inbox_box_name, "الوارد");
    assert!(!ctx.config.boxes.auto_route_desktop_to_inbox);
    assert!(ctx.rescan_requested);
    assert!(ctx.doc.state().boxes.iter().any(|b| b.title == "الوارد"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[path = "icon_safety_tests.rs"]
mod icon_safety_tests;
#[path = "restore_order_tests.rs"]
mod restore_order_tests;
