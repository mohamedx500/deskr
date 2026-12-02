#![forbid(unsafe_code)]
//! Watchdog `--guard` mode entrypoint for restoring OS defaults after unexpected host exit.

use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{JournalRecovery, RecoveryActor, should_guard_replay};
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{
    CrashHistoryStore, JournalStore, PlatformError, ProcessWatchdog, WatchdogWaitOutcome,
};
use thiserror::Error;

/// Errors returned by the `--guard` watchdog.
#[derive(Debug, Error)]
pub enum GuardError {
    /// Failed while waiting for host process or restoring journaled OS settings.
    #[error("guard operation failed: {0}")]
    Platform(#[from] PlatformError),
}

/// Outcome returned by [`run_monitored`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuardExitKind {
    /// `--host` exited cleanly (clean-exit event signaled or `exit_code == 0` with `clean_exit = true`).
    CleanHostExit,
    /// `--host` terminated abnormally; `--guard` restored defaults and recorded the crash.
    RestoredAfterCrash,
    /// No host PID or journal action was required.
    NoAction,
}

/// Parameters controlling `--guard` monitoring, clean-exit detection, and Safe Mode crash recording.
pub struct GuardOptions<'a> {
    /// Optional `--host` OS PID to monitor.
    pub host_pid: Option<u32>,
    /// Optional `--host` session identifier for journal replay fencing.
    pub expected_session_id: Option<u64>,
    /// Optional journal store for OS state restoration.
    pub journal: Option<&'a dyn JournalStore>,
    /// Optional zero-CPU OS process/event watchdog.
    pub watchdog: Option<&'a dyn ProcessWatchdog>,
    /// Optional named clean-exit event (`Local\deskr-guard-clean-<sid>-<pid>`).
    pub clean_event_name: Option<&'a str>,
    /// Optional persistent Safe Mode crash history store.
    pub crash_history: Option<&'a dyn CrashHistoryStore>,
    /// Optional fixed Unix epoch seconds for deterministic tests (`None` samples wall clock after wait).
    pub now_epoch_secs: Option<u64>,
    /// Safe Mode sliding window in seconds (`300` default).
    pub crash_window_secs: u64,
    /// Safe Mode crash threshold (`3` default).
    pub crash_threshold: u32,
}

/// Backward-compatible `--guard` entrypoint used by Phase 0 / R3 tests.
pub fn run(
    host_pid: Option<u32>,
    journal: Option<&dyn JournalStore>,
    watchdog: Option<&dyn ProcessWatchdog>,
) -> Result<(), GuardError> {
    let _ = run_monitored(GuardOptions {
        host_pid,
        expected_session_id: None,
        journal,
        watchdog,
        clean_event_name: None,
        crash_history: None,
        now_epoch_secs: None,
        crash_window_secs: 300,
        crash_threshold: 3,
    })?;
    Ok(())
}

/// Runs the `--guard` watchdog with clean-exit event coordination and Safe Mode crash recording.
pub fn run_monitored(opts: GuardOptions<'_>) -> Result<GuardExitKind, GuardError> {
    tracing::info!(
        product = PRODUCT_NAME,
        ipc_version = PROTOCOL_VERSION,
        host_pid = ?opts.host_pid,
        "initialized guard mode"
    );

    let mut clean_signal = false;
    let mut proc_exit_clean = false;
    if let (Some(pid), Some(wd)) = (opts.host_pid, opts.watchdog) {
        match wd.wait_for_exit_or_event(pid, opts.clean_event_name)? {
            WatchdogWaitOutcome::CleanExitEventSignaled => {
                tracing::info!(
                    host_pid = pid,
                    "clean-exit event signaled; skipping restore"
                );
                clean_signal = true;
            }
            WatchdogWaitOutcome::ProcessExited(status) => {
                proc_exit_clean = status.is_clean();
                tracing::info!(
                    host_pid = pid,
                    exit_code = status.exit_code,
                    "host process exited"
                );
            }
        }
    }

    if clean_signal {
        return Ok(GuardExitKind::CleanHostExit);
    }

    let crash_epoch_secs = opts.now_epoch_secs.unwrap_or_else(current_epoch_secs);
    let Some(store) = opts.journal else {
        return handle_no_journal(&opts, proc_exit_clean, crash_epoch_secs);
    };

    reconcile_journal_on_exit(store, &opts, proc_exit_clean, crash_epoch_secs)
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_secs())
}

fn handle_no_journal(
    opts: &GuardOptions<'_>,
    proc_exit_clean: bool,
    crash_epoch_secs: u64,
) -> Result<GuardExitKind, GuardError> {
    if opts.host_pid.is_some() && !proc_exit_clean {
        record_crash_if_present(
            opts,
            Some(crash_epoch_secs),
            crash_epoch_secs,
            "host exited abnormally without journal",
        )?;
        return Ok(GuardExitKind::RestoredAfterCrash);
    }
    Ok(GuardExitKind::NoAction)
}

fn reconcile_journal_on_exit(
    store: &dyn JournalStore,
    opts: &GuardOptions<'_>,
    proc_exit_clean: bool,
    crash_epoch_secs: u64,
) -> Result<GuardExitKind, GuardError> {
    let _lock = store.acquire_lock()?;
    match store.load_recoverable()? {
        JournalRecovery::Loaded(entry) => {
            handle_loaded_journal(store, &entry, opts, proc_exit_clean, crash_epoch_secs)
        }
        JournalRecovery::RecoveredFromBackup {
            journal: entry,
            quarantined_primary,
        } => {
            tracing::warn!(
                quarantined = ?quarantined_primary,
                "guard recovered journal from .bak"
            );
            handle_loaded_journal(store, &entry, opts, proc_exit_clean, crash_epoch_secs)
        }
        JournalRecovery::CorruptQuarantined { quarantined_paths } => {
            tracing::warn!(
                quarantined = ?quarantined_paths,
                "guard quarantined corrupt journal(s); recovering orphaned icons"
            );
            store.recover_orphaned_icons()?;
            record_crash_if_present(
                opts,
                None,
                crash_epoch_secs,
                "corrupt journal recovered by guard",
            )?;
            Ok(GuardExitKind::RestoredAfterCrash)
        }
        JournalRecovery::Missing => handle_no_journal(opts, proc_exit_clean, crash_epoch_secs),
    }
}

fn handle_loaded_journal(
    store: &dyn JournalStore,
    entry: &deskr_core::StateJournal,
    opts: &GuardOptions<'_>,
    proc_exit_clean: bool,
    crash_epoch_secs: u64,
) -> Result<GuardExitKind, GuardError> {
    if entry.clean_exit && (opts.host_pid.is_none() || proc_exit_clean) {
        return Ok(GuardExitKind::CleanHostExit);
    }
    if !should_guard_replay(entry, opts.host_pid, opts.expected_session_id) {
        tracing::info!(
            journal_pid = entry.host_pid,
            journal_session = entry.session_id,
            expected_pid = ?opts.host_pid,
            expected_session = ?opts.expected_session_id,
            "journal already clean or superseded by newer host session; skipping guard replay"
        );
        return Ok(if entry.clean_exit {
            GuardExitKind::CleanHostExit
        } else {
            GuardExitKind::NoAction
        });
    }
    if entry.needs_recovery() {
        tracing::warn!(
            host_pid = entry.host_pid,
            session_id = entry.session_id,
            "dirty journal detected; restoring defaults"
        );
        let replayed = store.restore_for_actor(
            RecoveryActor::Guard,
            opts.host_pid,
            opts.expected_session_id,
        )?;
        if !replayed {
            return Ok(GuardExitKind::NoAction);
        }
        record_crash_if_present(
            opts,
            Some(entry.session_id),
            crash_epoch_secs,
            "host terminated uncleanly; defaults restored by --guard",
        )?;
        return Ok(GuardExitKind::RestoredAfterCrash);
    }
    if !entry.clean_exit {
        store.mark_clean()?;
        record_crash_if_present(
            opts,
            Some(entry.session_id),
            crash_epoch_secs,
            "host exited without clean shutdown marker",
        )?;
        return Ok(GuardExitKind::RestoredAfterCrash);
    }
    Ok(GuardExitKind::CleanHostExit)
}

fn record_crash_if_present(
    opts: &GuardOptions<'_>,
    session_id: Option<u64>,
    crash_epoch_secs: u64,
    reason: &str,
) -> Result<(), GuardError> {
    let Some(crash_store) = opts.crash_history else {
        return Ok(());
    };
    let mut history = crash_store.load_recoverable()?;
    let sid = session_id.unwrap_or_else(|| history.distinct_corrupt_session_id(crash_epoch_secs));
    history.record_crash(
        sid,
        crash_epoch_secs,
        opts.crash_window_secs,
        opts.crash_threshold,
        reason,
    );
    crash_store.save(&history)?;
    Ok(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
