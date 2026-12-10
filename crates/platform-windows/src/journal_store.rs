//! Windows `JournalStore` and zero-CPU `ProcessWatchdog` implementations.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::{
    JournalRecovery, RecoveryActor, StateJournal, default_journal_path, should_guard_replay,
    should_restore_desktop_icons,
};
use deskr_platform::{
    AutostartManager, JournalStore, PlatformError, ProcessExitStatus, ProcessWatchdog,
    SingleInstanceGuard, WatchdogWaitOutcome,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    EVENT_MODIFY_STATE, GetExitCodeProcess, INFINITE, OpenEventW, OpenProcess,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, SYNCHRONIZATION_ACCESS_RIGHTS,
    WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::PCWSTR;

use crate::desktop_attach::ensure_default_desktop_on_current_thread;
use crate::icon_visibility::{read_desktop_icon_state, restore_icons_with_explorer_settle};
use crate::journal_lock::{WindowsJournalLock, restore_non_icon_snapshots};

/// Atomic JSON journal store backed by `deskr_core::StateJournal` and Win32 restoration.
#[derive(Debug, Clone)]
pub struct WindowsJournalStore {
    path: PathBuf,
}

impl WindowsJournalStore {
    /// Creates a journal store targeting an explicit `journal.json` path.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Resolves the default journal path (`DESKR_JOURNAL_PATH`, `portable.flag`, or `%LOCALAPPDATA%`).
    #[must_use]
    pub fn resolve_default() -> Self {
        if let Ok(override_path) = std::env::var("DESKR_JOURNAL_PATH")
            && !override_path.trim().is_empty()
        {
            return Self::new(PathBuf::from(override_path));
        }
        let exe_path = std::env::current_exe().ok();
        let exe_dir = exe_path.as_deref().and_then(Path::parent);
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        Self::new(default_journal_path(exe_dir, local_app_data.as_deref()))
    }

    /// Returns the resolved file path of `journal.json`.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Restores journaled autostart entry (invoked on `--restore-defaults`, NOT `--guard` crashes).
    pub fn restore_autostart_with(
        &self,
        autostart: &dyn AutostartManager,
    ) -> Result<(), PlatformError> {
        let _lock = WindowsJournalLock::acquire(&self.path)?;
        let loaded = match self.load_recoverable()? {
            JournalRecovery::Loaded(j)
            | JournalRecovery::RecoveredFromBackup { journal: j, .. } => Some(j),
            _ => None,
        };
        let Some(mut journal) = loaded else {
            return Ok(());
        };
        if let Some(ref mut snap) = journal.autostart
            && snap.modified_by_deskr
        {
            autostart.write_run_entry(
                crate::autostart::WindowsAutostartManager::default_entry_name(),
                snap.original_run_value.as_deref(),
            )?;
            snap.modified_by_deskr = false;
            journal.bump_generation(current_epoch_secs());
            self.save(&journal)?;
        }
        Ok(())
    }

    fn apply_journal_restore(
        &self,
        journal: &mut StateJournal,
        actor: RecoveryActor,
    ) -> Result<(), PlatformError> {
        let headless = std::env::var("DESKR_TEST_HEADLESS_DESKTOP").as_deref() == Ok("1");
        if let Some(ref mut icons) = journal.desktop_icons
            && icons.modified_by_deskr
        {
            if !headless {
                let allow_restore = match read_desktop_icon_state() {
                    Ok(live) => should_restore_desktop_icons(
                        icons,
                        live.registry_hide_icons,
                        live.shell_hide_icons,
                    ),
                    Err(_) => icons.original_defview_visible,
                };
                if allow_restore {
                    restore_icons_with_explorer_settle()?;
                }
            }
            icons.modified_by_deskr = false;
        }
        restore_non_icon_snapshots(journal, headless)?;
        if !headless {
            invalidate_desktop_shell();
        }
        journal.mark_recovered(actor, current_epoch_secs());
        self.save(journal)?;
        Ok(())
    }
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_secs().max(1))
}

fn invalidate_desktop_shell() {
    use windows::Win32::Graphics::Gdi::{
        InvalidateRect, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    // SAFETY: Non-blocking invalidation of `Progman` clears any residual wallpaper frames after recovery.
    if let Ok(progman) = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }
        && !progman.0.is_null()
    {
        // SAFETY: `progman` is a live shell window handle.
        unsafe {
            let _ = InvalidateRect(Some(progman), None, true);
            let _ = RedrawWindow(
                Some(progman),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
    }
}

impl JournalStore for WindowsJournalStore {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        StateJournal::load(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("journal load error: {e}")))
    }

    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        let _lock = WindowsJournalLock::acquire(&self.path)?;
        journal
            .save_atomic(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("journal save error: {e}")))
    }

    fn mark_clean(&self) -> Result<(), PlatformError> {
        let _lock = WindowsJournalLock::acquire(&self.path)?;
        let Some(mut journal) = self.load()? else {
            return Ok(());
        };
        if !journal.clean_exit {
            journal.phase = deskr_core::JournalPhase::CleanExit;
            journal.clean_exit = true;
            journal.bump_generation(current_epoch_secs());
            self.save(&journal)?;
        }
        Ok(())
    }

    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        let _lock = WindowsJournalLock::acquire(&self.path)?;
        StateJournal::load_with_recovery(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("journal recovery error: {e}")))
    }

    fn acquire_lock(&self) -> Result<Box<dyn SingleInstanceGuard>, PlatformError> {
        Ok(Box::new(WindowsJournalLock::acquire(&self.path)?))
    }

    fn recover_orphaned_icons(&self) -> Result<(), PlatformError> {
        let _lock = WindowsJournalLock::acquire(&self.path)?;
        if std::env::var("DESKR_TEST_HEADLESS_DESKTOP").as_deref() == Ok("1") {
            return Ok(());
        }
        let _attachment = ensure_default_desktop_on_current_thread()?;
        let current = read_desktop_icon_state()?;
        if current.registry_hide_icons.unwrap_or(0) == 0
            && !current.shell_hide_icons
            && (!current.defview_visible || !current.listview_visible)
        {
            restore_icons_with_explorer_settle()?;
        }
        // Guarantee native Explorer taskbar is visible and Deskr shell menu is removed after recovery.
        crate::personalization_os_theme::ensure_native_taskbar_visible();
        crate::shell_context_menu::cleanup_registered_desktop_menu();
        invalidate_desktop_shell();
        Ok(())
    }

    fn restore_defaults(&self) -> Result<(), PlatformError> {
        let _ = self.restore_for_actor(RecoveryActor::RestoreDefaultsCli, None, None)?;
        Ok(())
    }

    fn restore_for_actor(
        &self,
        actor: RecoveryActor,
        expected_pid: Option<u32>,
        expected_session_id: Option<u64>,
    ) -> Result<bool, PlatformError> {
        let _lock = WindowsJournalLock::acquire(&self.path)?;
        let _attachment = ensure_default_desktop_on_current_thread()?;
        match self.load_recoverable()? {
            JournalRecovery::Loaded(mut journal) => {
                if actor == RecoveryActor::Guard
                    && !should_guard_replay(&journal, expected_pid, expected_session_id)
                {
                    return Ok(false);
                }
                self.apply_journal_restore(&mut journal, actor)?;
                Ok(true)
            }
            JournalRecovery::RecoveredFromBackup {
                mut journal,
                quarantined_primary,
            } => {
                tracing::warn!(
                    quarantined = ?quarantined_primary,
                    path = %self.path.display(),
                    "recovered journal from .bak before restoring defaults"
                );
                if actor == RecoveryActor::Guard
                    && !should_guard_replay(&journal, expected_pid, expected_session_id)
                {
                    return Ok(false);
                }
                self.apply_journal_restore(&mut journal, actor)?;
                Ok(true)
            }
            JournalRecovery::CorruptQuarantined { quarantined_paths } => {
                tracing::warn!(
                    quarantined = ?quarantined_paths,
                    path = %self.path.display(),
                    "quarantined corrupt journal(s); running orphaned icon recovery"
                );
                self.recover_orphaned_icons()?;
                Ok(true)
            }
            JournalRecovery::Missing => {
                self.recover_orphaned_icons()?;
                Ok(false)
            }
        }
    }
}

/// Zero-CPU process exit monitor using `OpenProcess(SYNCHRONIZE)` + `WaitForMultipleObjects(INFINITE)`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsProcessWatchdog;

impl ProcessWatchdog for WindowsProcessWatchdog {
    fn wait_for_process_exit(&self, pid: u32) -> Result<ProcessExitStatus, PlatformError> {
        match self.wait_for_exit_or_event(pid, None)? {
            WatchdogWaitOutcome::CleanExitEventSignaled => Ok(ProcessExitStatus { exit_code: 0 }),
            WatchdogWaitOutcome::ProcessExited(status) => Ok(status),
        }
    }

    fn wait_for_exit_or_event(
        &self,
        pid: u32,
        clean_event_name: Option<&str>,
    ) -> Result<WatchdogWaitOutcome, PlatformError> {
        let clean_event = clean_event_name.and_then(open_clean_exit_event);
        let Some(proc_handle) = open_process_for_wait(pid)? else {
            let clean = clean_event.is_some_and(is_event_signaled);
            close_opt(clean_event);
            return Ok(if clean {
                WatchdogWaitOutcome::CleanExitEventSignaled
            } else {
                WatchdogWaitOutcome::ProcessExited(ProcessExitStatus { exit_code: 1 })
            });
        };

        let outcome = wait_handles(proc_handle, clean_event, pid);
        close_opt(clean_event);
        // SAFETY: `proc_handle` is owned by this function and closed before returning.
        let _ = unsafe { CloseHandle(proc_handle) };
        outcome
    }
}

fn wait_handles(
    proc_handle: HANDLE,
    clean_event: Option<HANDLE>,
    pid: u32,
) -> Result<WatchdogWaitOutcome, PlatformError> {
    if let Some(ev) = clean_event {
        let handles = [ev, proc_handle];
        // SAFETY: Both `ev` and `proc_handle` are valid waitable Win32 handles.
        let rc = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        if rc == WAIT_OBJECT_0 || is_event_signaled(ev) {
            return Ok(WatchdogWaitOutcome::CleanExitEventSignaled);
        }
        if rc.0 == WAIT_OBJECT_0.0 + 1 {
            return Ok(WatchdogWaitOutcome::ProcessExited(read_exit_code(
                proc_handle,
            )));
        }
        return Err(PlatformError::OperationFailed(format!(
            "WaitForMultipleObjects(pid={pid}) returned {}",
            rc.0
        )));
    }

    // SAFETY: `proc_handle` is an open process handle with `PROCESS_SYNCHRONIZE`.
    let rc = unsafe { WaitForSingleObject(proc_handle, INFINITE) };
    if rc != WAIT_OBJECT_0 {
        return Err(PlatformError::OperationFailed(format!(
            "WaitForSingleObject(pid={pid}) returned {}",
            rc.0
        )));
    }
    Ok(WatchdogWaitOutcome::ProcessExited(read_exit_code(
        proc_handle,
    )))
}

fn read_exit_code(proc_handle: HANDLE) -> ProcessExitStatus {
    let mut exit_code = 1u32;
    // SAFETY: `proc_handle` may have `PROCESS_QUERY_LIMITED_INFORMATION`; failure keeps `1`.
    let _ = unsafe { GetExitCodeProcess(proc_handle, &mut exit_code) };
    ProcessExitStatus { exit_code }
}

fn open_clean_exit_event(name: &str) -> Option<HANDLE> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let access = SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000); // SYNCHRONIZE
    let _unused = EVENT_MODIFY_STATE;
    // SAFETY: `wide` is NUL-terminated UTF-16 opening an existing named event read-only (`SYNCHRONIZE`).
    unsafe { OpenEventW(access, false, PCWSTR(wide.as_ptr())) }.ok()
}

fn is_event_signaled(ev: HANDLE) -> bool {
    // SAFETY: `WaitForSingleObject(..., 0)` non-blockingly polls event state.
    let rc = unsafe { WaitForSingleObject(ev, 0) };
    rc == WAIT_OBJECT_0
}

fn close_opt(handle: Option<HANDLE>) {
    if let Some(h) = handle
        && !h.is_invalid()
    {
        // SAFETY: `h` is an owned event handle.
        let _ = unsafe { CloseHandle(h) };
    }
}

fn open_process_for_wait(pid: u32) -> Result<Option<HANDLE>, PlatformError> {
    let access = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION;
    // SAFETY: `OpenProcess` with read-only synchronization/query flags has no pointer preconditions.
    match unsafe { OpenProcess(access, false, pid) } {
        Ok(handle) => Ok(Some(handle)),
        Err(err) if err.code() == ERROR_ACCESS_DENIED.into() => {
            // SAFETY: Retry with minimal `PROCESS_SYNCHRONIZE` access if query access was denied.
            match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
                Ok(handle) => Ok(Some(handle)),
                Err(retry_err)
                    if retry_err.code() == ERROR_ACCESS_DENIED.into()
                        || retry_err.code() == ERROR_INVALID_PARAMETER.into() =>
                {
                    tracing::warn!(
                        pid,
                        error = %retry_err,
                        "cannot open host PID; proceeding directly to journal check"
                    );
                    Ok(None)
                }
                Err(retry_err) => Err(PlatformError::OperationFailed(format!(
                    "OpenProcess(pid={pid}) failed: {retry_err}"
                ))),
            }
        }
        Err(err) if err.code() == ERROR_INVALID_PARAMETER.into() => Ok(None),
        Err(err) => Err(PlatformError::OperationFailed(format!(
            "OpenProcess(pid={pid}) failed: {err}"
        ))),
    }
}
