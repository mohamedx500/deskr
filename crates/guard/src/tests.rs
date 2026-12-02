use super::*;
use deskr_core::{CrashHistory, DesktopIconSnapshot, IconHideMechanism, StateJournal};
use deskr_platform::ProcessExitStatus;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

struct MockJournal {
    recovery: RefCell<JournalRecovery>,
    restored: AtomicBool,
    orphaned_recovered: AtomicBool,
    marked_clean: AtomicBool,
}

impl MockJournal {
    fn with_entry(entry: Option<StateJournal>) -> Self {
        let rec = match entry {
            Some(j) => JournalRecovery::Loaded(j),
            None => JournalRecovery::Missing,
        };
        Self::with_recovery(rec)
    }

    fn with_recovery(recovery: JournalRecovery) -> Self {
        Self {
            recovery: RefCell::new(recovery),
            restored: AtomicBool::new(false),
            orphaned_recovered: AtomicBool::new(false),
            marked_clean: AtomicBool::new(false),
        }
    }
}

impl JournalStore for MockJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(match &*self.recovery.borrow() {
            JournalRecovery::Loaded(j)
            | JournalRecovery::RecoveredFromBackup { journal: j, .. } => Some(j.clone()),
            JournalRecovery::Missing | JournalRecovery::CorruptQuarantined { .. } => None,
        })
    }

    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        *self.recovery.borrow_mut() = JournalRecovery::Loaded(journal.clone());
        Ok(())
    }

    fn mark_clean(&self) -> Result<(), PlatformError> {
        self.marked_clean.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        Ok(self.recovery.borrow().clone())
    }

    fn recover_orphaned_icons(&self) -> Result<(), PlatformError> {
        self.orphaned_recovered.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn restore_defaults(&self) -> Result<(), PlatformError> {
        self.restored.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct MockWatchdog {
    pid_seen: AtomicU32,
    outcome: WatchdogWaitOutcome,
}

impl ProcessWatchdog for MockWatchdog {
    fn wait_for_process_exit(&self, pid: u32) -> Result<ProcessExitStatus, PlatformError> {
        self.pid_seen.store(pid, Ordering::SeqCst);
        Ok(match self.outcome {
            WatchdogWaitOutcome::CleanExitEventSignaled => ProcessExitStatus { exit_code: 0 },
            WatchdogWaitOutcome::ProcessExited(s) => s,
        })
    }

    fn wait_for_exit_or_event(
        &self,
        pid: u32,
        _clean_event_name: Option<&str>,
    ) -> Result<WatchdogWaitOutcome, PlatformError> {
        self.pid_seen.store(pid, Ordering::SeqCst);
        Ok(self.outcome)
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
fn guard_waits_for_pid_and_restores_dirty_journal_and_records_crash() {
    let mut dirty = StateJournal::new(1, 1234, 100);
    dirty.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    let journal = MockJournal::with_entry(Some(dirty));
    let watchdog = MockWatchdog {
        pid_seen: AtomicU32::new(0),
        outcome: WatchdogWaitOutcome::ProcessExited(ProcessExitStatus { exit_code: 1 }),
    };
    let crashes = MockCrashStore(RefCell::new(CrashHistory::new()));

    let res = run_monitored(GuardOptions {
        host_pid: Some(1234),
        expected_session_id: Some(1),
        journal: Some(&journal),
        watchdog: Some(&watchdog),
        clean_event_name: Some("Local\\clean"),
        crash_history: Some(&crashes),
        now_epoch_secs: Some(500),
        crash_window_secs: 300,
        crash_threshold: 3,
    });
    assert_eq!(res.ok(), Some(GuardExitKind::RestoredAfterCrash));
    assert_eq!(watchdog.pid_seen.load(Ordering::SeqCst), 1234);
    assert!(journal.restored.load(Ordering::SeqCst));
    assert_eq!(crashes.0.borrow().recent_crashes_epoch_secs, vec![500]);
}

#[test]
fn guard_skips_restore_and_crash_when_clean_event_signaled() {
    let mut dirty = StateJournal::new(2, 5678, 200);
    dirty.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    let journal = MockJournal::with_entry(Some(dirty));
    let watchdog = MockWatchdog {
        pid_seen: AtomicU32::new(0),
        outcome: WatchdogWaitOutcome::CleanExitEventSignaled,
    };
    let crashes = MockCrashStore(RefCell::new(CrashHistory::new()));

    let res = run_monitored(GuardOptions {
        host_pid: Some(5678),
        expected_session_id: Some(2),
        journal: Some(&journal),
        watchdog: Some(&watchdog),
        clean_event_name: Some("Local\\clean"),
        crash_history: Some(&crashes),
        now_epoch_secs: Some(600),
        crash_window_secs: 300,
        crash_threshold: 3,
    });
    assert_eq!(res.ok(), Some(GuardExitKind::CleanHostExit));
    assert!(!journal.restored.load(Ordering::SeqCst));
    assert!(crashes.0.borrow().recent_crashes_epoch_secs.is_empty());
}

#[test]
fn guard_recovers_from_corrupt_quarantined_and_bak() {
    let mut dirty = StateJournal::new(3, 999, 300);
    dirty.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    let from_bak = MockJournal::with_recovery(JournalRecovery::RecoveredFromBackup {
        journal: dirty,
        quarantined_primary: Some("journal.json.corrupt".into()),
    });
    assert!(run(None, Some(&from_bak), None).is_ok());
    assert!(from_bak.restored.load(Ordering::SeqCst));

    let corrupt = MockJournal::with_recovery(JournalRecovery::CorruptQuarantined {
        quarantined_paths: vec!["journal.json.corrupt".into()],
    });
    assert!(run(None, Some(&corrupt), None).is_ok());
    assert!(corrupt.orphaned_recovered.load(Ordering::SeqCst));
}

#[test]
fn guard_samples_crash_timestamp_after_wait_when_now_is_none() {
    struct DelayedCrashWatchdog {
        target_epoch_secs: u64,
    }
    impl ProcessWatchdog for DelayedCrashWatchdog {
        fn wait_for_process_exit(&self, _pid: u32) -> Result<ProcessExitStatus, PlatformError> {
            Ok(ProcessExitStatus { exit_code: 1 })
        }

        fn wait_for_exit_or_event(
            &self,
            _pid: u32,
            _clean_event_name: Option<&str>,
        ) -> Result<WatchdogWaitOutcome, PlatformError> {
            while current_epoch_secs() < self.target_epoch_secs {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Ok(WatchdogWaitOutcome::ProcessExited(ProcessExitStatus {
                exit_code: 1,
            }))
        }
    }

    let before_wait = current_epoch_secs();
    let target = before_wait + 2;
    let mut history = CrashHistory::new();
    // Two crashes from 299s before wait started: if guard sampled before wait,
    // cutoff would be before_wait - 300 and falsely engage Safe Mode.
    history.record_crash(10, before_wait - 299, 300, 3, "old 1");
    history.record_crash(11, before_wait - 299, 300, 3, "old 2");

    let dirty = StateJournal::new(12, 4242, before_wait);
    let journal = MockJournal::with_entry(Some(dirty));
    let watchdog = DelayedCrashWatchdog {
        target_epoch_secs: target,
    };
    let crashes = MockCrashStore(RefCell::new(history));

    let res = run_monitored(GuardOptions {
        host_pid: Some(4242),
        expected_session_id: Some(12),
        journal: Some(&journal),
        watchdog: Some(&watchdog),
        clean_event_name: None,
        crash_history: Some(&crashes),
        now_epoch_secs: None,
        crash_window_secs: 300,
        crash_threshold: 3,
    });
    assert_eq!(res.ok(), Some(GuardExitKind::RestoredAfterCrash));
    let saved = crashes.0.borrow();
    assert!(!saved.safe_mode_active);
    assert_eq!(saved.recent_crashes_epoch_secs.len(), 1);
    assert!(saved.recent_crashes_epoch_secs[0] >= target);
}

#[test]
fn guard_corrupt_quarantined_same_second_crashes_are_distinct_and_trigger_safe_mode() {
    let corrupt = MockJournal::with_recovery(JournalRecovery::CorruptQuarantined {
        quarantined_paths: vec!["journal.json.corrupt".into()],
    });
    let crashes = MockCrashStore(RefCell::new(CrashHistory::new()));

    for i in 0..3 {
        let res = run_monitored(GuardOptions {
            host_pid: None,
            expected_session_id: None,
            journal: Some(&corrupt),
            watchdog: None,
            clean_event_name: None,
            crash_history: Some(&crashes),
            now_epoch_secs: Some(1_700_000_000),
            crash_window_secs: 300,
            crash_threshold: 3,
        });
        assert_eq!(res.ok(), Some(GuardExitKind::RestoredAfterCrash));
        let hist = crashes.0.borrow();
        assert_eq!(hist.recent_crashes_epoch_secs.len(), i + 1);
        assert_eq!(hist.safe_mode_active, i == 2);
    }
}

#[test]
fn stale_guard_is_fenced_out_when_newer_host_session_owns_journal() {
    let mut newer = StateJournal::new(999, 8888, 500);
    newer.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    let journal = MockJournal::with_entry(Some(newer));
    let watchdog = MockWatchdog {
        pid_seen: AtomicU32::new(0),
        outcome: WatchdogWaitOutcome::ProcessExited(ProcessExitStatus { exit_code: 1 }),
    };
    let crashes = MockCrashStore(RefCell::new(CrashHistory::new()));

    // Old guard watching PID 1234 / session 1 wakes up after newer host 8888 / session 999 started.
    let res = run_monitored(GuardOptions {
        host_pid: Some(1234),
        expected_session_id: Some(1),
        journal: Some(&journal),
        watchdog: Some(&watchdog),
        clean_event_name: None,
        crash_history: Some(&crashes),
        now_epoch_secs: Some(700),
        crash_window_secs: 300,
        crash_threshold: 3,
    });
    assert_eq!(res.ok(), Some(GuardExitKind::NoAction));
    assert!(!journal.restored.load(Ordering::SeqCst));
    assert!(crashes.0.borrow().recent_crashes_epoch_secs.is_empty());
}
