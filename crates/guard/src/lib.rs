#![forbid(unsafe_code)]
//! Watchdog `--guard` mode entrypoint for restoring OS defaults after unexpected host exit.

use deskr_core::brand::PRODUCT_NAME;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{JournalStore, PlatformError};
use thiserror::Error;

/// Errors returned by the `--guard` watchdog.
#[derive(Debug, Error)]
pub enum GuardError {
    /// Failed to restore journaled OS settings.
    #[error("journal restoration failed: {0}")]
    Restore(#[from] PlatformError),
}

/// Runs the `--guard` watchdog against an optional host PID and optional journal restorer.
pub fn run(host_pid: Option<u32>, journal: Option<&dyn JournalStore>) -> Result<(), GuardError> {
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        host_pid = ?host_pid,
        "initialized guard mode"
    );
    if let Some(store) = journal {
        store.restore_defaults()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockJournal(AtomicBool);

    impl JournalStore for MockJournal {
        fn restore_defaults(&self) -> Result<(), PlatformError> {
            self.0.store(true, Ordering::SeqCst);
            Ok(())
        }
    }

    #[test]
    fn guard_invokes_journal_restore_when_present() {
        let journal = MockJournal(AtomicBool::new(false));
        assert!(run(Some(1234), Some(&journal)).is_ok());
        assert!(journal.0.load(Ordering::SeqCst));
    }
}
