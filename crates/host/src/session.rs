//! Startup self-heal, Safe Mode crash attribution, and journaled session lifecycle.

use deskr_core::{
    DesktopIconSnapshot, IconHideMechanism, JournalPhase, JournalRecovery, RecoveryActor,
    StateJournal, should_restore_desktop_icons,
};
use deskr_platform::{CrashHistoryStore, DesktopHost, JournalStore};

use crate::HostError;

/// Summary produced by [`startup_self_heal_with_crashes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfHealReport {
    /// Whether an unclean previous session or corrupt journal required healing.
    pub healed: bool,
    /// Whether Safe Mode is active for the upcoming `--host` session.
    pub safe_mode_active: bool,
    /// Optional reason Safe Mode engaged.
    pub safe_mode_reason: Option<String>,
    /// Crash count observed in the configured sliding window.
    pub recent_crash_count: u32,
}

/// Performs startup self-heal if an existing `journal.json` indicates an unclean exit or corruption.
///
/// Returns `Ok(true)` if restoration or orphaned-icon recovery ran, `Ok(false)` otherwise.
pub fn startup_self_heal(journal_store: &dyn JournalStore) -> Result<bool, HostError> {
    let _lock = journal_store.acquire_lock()?;
    match journal_store.load_recoverable()? {
        JournalRecovery::Loaded(existing) => heal_loaded_journal(journal_store, &existing),
        JournalRecovery::RecoveredFromBackup {
            journal: existing,
            quarantined_primary,
        } => {
            tracing::warn!(
                quarantined = ?quarantined_primary,
                previous_pid = existing.host_pid,
                "recovered journal from .bak during startup self-heal"
            );
            heal_loaded_journal(journal_store, &existing)
        }
        JournalRecovery::CorruptQuarantined { quarantined_paths } => {
            tracing::warn!(
                quarantined = ?quarantined_paths,
                "quarantined corrupt journal(s) on startup; checking orphaned icons"
            );
            journal_store.recover_orphaned_icons()?;
            Ok(true)
        }
        JournalRecovery::Missing => Ok(false),
    }
}

/// Runs startup self-heal AND updates [`deskr_core::CrashHistory`] to enforce 3-in-5m Safe Mode.
pub fn startup_self_heal_with_crashes(
    journal_store: &dyn JournalStore,
    crash_store: &dyn CrashHistoryStore,
    now_epoch_secs: u64,
    window_secs: u64,
    threshold: u32,
) -> Result<SelfHealReport, HostError> {
    let _lock = journal_store.acquire_lock()?;
    let mut history = crash_store.load_recoverable()?;
    let mut history_dirty = false;
    let recovery = journal_store.load_recoverable()?;
    let healed = apply_journal_recovery_to_crashes(
        journal_store,
        recovery,
        &mut history,
        &mut history_dirty,
        now_epoch_secs,
        window_secs,
        threshold,
    )?;

    if history_dirty {
        crash_store.save(&history)?;
    }

    Ok(SelfHealReport {
        healed,
        safe_mode_active: history.safe_mode_active,
        safe_mode_reason: history.safe_mode_reason.clone(),
        recent_crash_count: history.recent_crash_count(now_epoch_secs, window_secs),
    })
}

fn apply_journal_recovery_to_crashes(
    journal_store: &dyn JournalStore,
    recovery: JournalRecovery,
    history: &mut deskr_core::CrashHistory,
    history_dirty: &mut bool,
    now_epoch_secs: u64,
    window_secs: u64,
    threshold: u32,
) -> Result<bool, HostError> {
    match recovery {
        JournalRecovery::Loaded(mut existing) => process_previous_journal(
            journal_store,
            &mut existing,
            history,
            history_dirty,
            now_epoch_secs,
            window_secs,
            threshold,
        ),
        JournalRecovery::RecoveredFromBackup {
            journal: mut existing,
            quarantined_primary,
        } => {
            tracing::warn!(
                quarantined = ?quarantined_primary,
                previous_pid = existing.host_pid,
                "recovered journal from .bak during startup self-heal"
            );
            process_previous_journal(
                journal_store,
                &mut existing,
                history,
                history_dirty,
                now_epoch_secs,
                window_secs,
                threshold,
            )
        }
        JournalRecovery::CorruptQuarantined { quarantined_paths } => {
            tracing::warn!(
                quarantined = ?quarantined_paths,
                "quarantined corrupt journal(s) on startup; checking orphaned icons"
            );
            journal_store.recover_orphaned_icons()?;
            let corrupt_session_id = history.distinct_corrupt_session_id(now_epoch_secs);
            history.record_crash(
                corrupt_session_id,
                now_epoch_secs,
                window_secs,
                threshold,
                "corrupt session journal recovered on startup",
            );
            *history_dirty = true;
            Ok(true)
        }
        JournalRecovery::Missing => Ok(false),
    }
}

fn process_previous_journal(
    journal_store: &dyn JournalStore,
    existing: &mut StateJournal,
    history: &mut deskr_core::CrashHistory,
    history_dirty: &mut bool,
    now_epoch_secs: u64,
    window_secs: u64,
    threshold: u32,
) -> Result<bool, HostError> {
    if existing.needs_recovery() || !existing.clean_exit {
        tracing::warn!(
            previous_pid = existing.host_pid,
            session_id = existing.session_id,
            "unclean previous session detected; executing startup self-heal"
        );
        if existing.needs_recovery() {
            let _ = journal_store.restore_for_actor(RecoveryActor::StartupSelfHeal, None, None)?;
        } else {
            journal_store.mark_clean()?;
        }
        history.record_crash(
            existing.session_id,
            now_epoch_secs,
            window_secs,
            threshold,
            "unclean previous host exit detected at startup",
        );
        *history_dirty = true;
        return Ok(true);
    }
    if existing.recovered_by_guard {
        history.record_crash(
            existing.session_id,
            now_epoch_secs,
            window_secs,
            threshold,
            "previous host crash recovered by --guard",
        );
        existing.recovered_by_guard = false;
        journal_store.save(existing)?;
        *history_dirty = true;
        return Ok(true);
    }
    Ok(false)
}

fn heal_loaded_journal(
    journal_store: &dyn JournalStore,
    existing: &StateJournal,
) -> Result<bool, HostError> {
    if existing.needs_recovery() {
        tracing::warn!(
            previous_pid = existing.host_pid,
            session_id = existing.session_id,
            "unclean previous session detected; executing startup self-heal"
        );
        let _ = journal_store.restore_for_actor(RecoveryActor::StartupSelfHeal, None, None)?;
        return Ok(true);
    }
    Ok(false)
}

/// Captures baseline icon state, writes an active `journal.json`, and optionally hides icons.
pub fn begin_session(
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    session_id: u64,
    host_pid: u32,
    started_at_epoch_secs: u64,
    hide_icons: bool,
) -> Result<StateJournal, HostError> {
    let _lock = journal_store.acquire_lock()?;
    let _healed = startup_self_heal(journal_store)?;
    let baseline = host.desktop_icon_state()?;
    let should_hide = hide_icons && baseline.defview_visible;

    let mut journal = StateJournal::new(session_id, host_pid, started_at_epoch_secs);
    journal.phase = if should_hide {
        JournalPhase::PendingMutation
    } else {
        JournalPhase::Active
    };
    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: baseline.registry_hide_icons,
        original_f_hide_icons: baseline.shell_hide_icons,
        original_defview_visible: baseline.defview_visible,
        original_listview_visible: baseline.listview_visible,
        mechanism: if should_hide {
            IconHideMechanism::WindowVisibility
        } else {
            IconHideMechanism::None
        },
        modified_by_deskr: should_hide,
    });
    journal_store.save(&journal)?;

    if should_hide {
        host.set_desktop_icons_visible(false)?;
        journal.phase = JournalPhase::Active;
        journal.bump_generation(started_at_epoch_secs);
        journal_store.save(&journal)?;
    }
    Ok(journal)
}

/// Gracefully restores desktop icons modified by this session and marks `clean_exit = true`.
pub fn end_session(
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<(), HostError> {
    let _lock = journal_store.acquire_lock()?;
    if let Some(ref mut icons) = journal.desktop_icons
        && icons.modified_by_deskr
    {
        let allow_restore = match host.desktop_icon_state() {
            Ok(live) => should_restore_desktop_icons(
                icons,
                live.registry_hide_icons,
                live.shell_hide_icons,
            ),
            Err(_) => icons.original_defview_visible,
        };
        if allow_restore {
            host.set_desktop_icons_visible(true)?;
        }
        icons.modified_by_deskr = false;
    }
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(journal.updated_at_epoch_secs, |d| d.as_secs());
    journal.phase = JournalPhase::CleanExit;
    journal.clean_exit = true;
    journal.recovered_by_guard = false;
    journal.bump_generation(now_secs);
    journal_store.save(journal)?;
    Ok(())
}
