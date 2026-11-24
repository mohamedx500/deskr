#![forbid(unsafe_code)]
//! Watchdog `--guard` mode entrypoint for restoring OS defaults after unexpected host exit.

use deskr_core::JournalRecovery;
use deskr_core::brand::PRODUCT_NAME;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{JournalStore, PlatformError, ProcessWatchdog};
use thiserror::Error;

/// Errors returned by the `--guard` watchdog.
#[derive(Debug, Error)]
pub enum GuardError {
    /// Failed while waiting for host process or restoring journaled OS settings.
    #[error("guard operation failed: {0}")]
    Platform(#[from] PlatformError),
}

/// Runs the `--guard` watchdog against an optional host PID, journal store, and process watchdog.
pub fn run(
    host_pid: Option<u32>,
    journal: Option<&dyn JournalStore>,
    watchdog: Option<&dyn ProcessWatchdog>,
) -> Result<(), GuardError> {
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        host_pid = ?host_pid,
        "initialized guard mode"
    );

    if let (Some(pid), Some(wd)) = (host_pid, watchdog) {
        let status = wd.wait_for_process_exit(pid)?;
        tracing::info!(
            host_pid = pid,
            exit_code = status.exit_code,
            "host process exited"
        );
    }

    if let Some(store) = journal {
        match store.load_recoverable()? {
            JournalRecovery::Loaded(entry) => handle_loaded_journal(store, &entry)?,
            JournalRecovery::RecoveredFromBackup {
                journal: entry,
                quarantined_primary,
            } => {
                tracing::warn!(
                    quarantined = ?quarantined_primary,
                    "guard recovered journal from .bak"
                );
                handle_loaded_journal(store, &entry)?;
            }
            JournalRecovery::CorruptQuarantined { quarantined_paths } => {
                tracing::warn!(
                    quarantined = ?quarantined_paths,
                    "guard quarantined corrupt journal(s); recovering orphaned icons"
                );
                store.recover_orphaned_icons()?;
            }
            JournalRecovery::Missing => {}
        }
    }
    Ok(())
}

fn handle_loaded_journal(
    store: &dyn JournalStore,
    entry: &deskr_core::StateJournal,
) -> Result<(), GuardError> {
    if entry.needs_recovery() {
        tracing::warn!(
            host_pid = entry.host_pid,
            "dirty journal detected; restoring defaults"
        );
        store.restore_defaults()?;
    } else if !entry.clean_exit {
        store.mark_clean()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::{DesktopIconSnapshot, IconHideMechanism, StateJournal};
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

    struct MockWatchdog(AtomicU32);

    impl ProcessWatchdog for MockWatchdog {
        fn wait_for_process_exit(&self, pid: u32) -> Result<ProcessExitStatus, PlatformError> {
            self.0.store(pid, Ordering::SeqCst);
            Ok(ProcessExitStatus { exit_code: 1 })
        }
    }

    #[test]
    fn guard_waits_for_pid_and_restores_dirty_journal() {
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
        let watchdog = MockWatchdog(AtomicU32::new(0));

        assert!(run(Some(1234), Some(&journal), Some(&watchdog)).is_ok());
        assert_eq!(watchdog.0.load(Ordering::SeqCst), 1234);
        assert!(journal.restored.load(Ordering::SeqCst));
    }

    #[test]
    fn guard_skips_restore_when_journal_is_clean() {
        let mut clean = StateJournal::new(2, 5678, 200);
        clean.clean_exit = true;
        let journal = MockJournal::with_entry(Some(clean));
        let watchdog = MockWatchdog(AtomicU32::new(0));

        assert!(run(Some(5678), Some(&journal), Some(&watchdog)).is_ok());
        assert_eq!(watchdog.0.load(Ordering::SeqCst), 5678);
        assert!(!journal.restored.load(Ordering::SeqCst));
        assert!(!journal.marked_clean.load(Ordering::SeqCst));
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
}
