//! Windows `JournalStore` and zero-CPU `ProcessWatchdog` implementations.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use deskr_core::{JournalRecovery, StateJournal, default_journal_path};
use deskr_platform::{
    AutostartManager, JournalStore, PlatformError, ProcessExitStatus, ProcessWatchdog,
    WatchdogWaitOutcome,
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
use crate::icon_visibility::{read_desktop_icon_state, set_desktop_icons_visible};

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
            self.save(&journal)?;
        }
        Ok(())
    }

    fn apply_journal_restore(&self, journal: &mut StateJournal) -> Result<(), PlatformError> {
        let headless = std::env::var("DESKR_TEST_HEADLESS_DESKTOP").as_deref() == Ok("1");
        if let Some(ref mut icons) = journal.desktop_icons
            && icons.modified_by_deskr
        {
            if !headless && icons.original_defview_visible {
                restore_icons_with_explorer_settle()?;
            }
            icons.modified_by_deskr = false;
        }
        if let Some(ref mut wp) = journal.wallpaper
            && wp.modified_by_deskr
        {
            if !headless {
                let mut mgr = crate::wallpaper_manager::WindowsWallpaperManager;
                deskr_platform::WallpaperManager::restore_snapshot(&mut mgr, wp)?;
            }
            wp.modified_by_deskr = false;
        }
        if let Some(ref mut cur) = journal.cursors
            && cur.modified_by_deskr
        {
            let mut cmgr = if headless {
                crate::cursor_manager::WindowsCursorManager::with_test_subkey(format!(
                    r"Software\deskr_test_cursors_{}",
                    std::process::id()
                ))
            } else {
                crate::cursor_manager::WindowsCursorManager::new()
            };
            deskr_platform::CursorManager::restore_snapshot(&mut cmgr, cur)?;
            cmgr.cleanup_test_subkey();
            cur.modified_by_deskr = false;
        }
        if let Some(ref mut pers) = journal.personalization
            && pers.modified_by_deskr
        {
            let mut pmgr = if headless {
                crate::personalization_manager::WindowsPersonalizationManager::with_test_subkey(
                    format!(r"Software\deskr_test_pers_{}", std::process::id()),
                )
            } else {
                crate::personalization_manager::WindowsPersonalizationManager::new()
            };
            deskr_platform::PersonalizationManager::restore_snapshot(&mut pmgr, pers)?;
            pmgr.cleanup_test_subkey();
            pers.modified_by_deskr = false;
        }
        if !journal.clean_exit {
            journal.recovered_by_guard = true;
        }
        journal.clean_exit = true;
        self.save(journal)?;
        Ok(())
    }
}

impl JournalStore for WindowsJournalStore {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        StateJournal::load(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("journal load error: {e}")))
    }

    fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
        journal
            .save_atomic(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("journal save error: {e}")))
    }

    fn mark_clean(&self) -> Result<(), PlatformError> {
        let Some(mut journal) = self.load()? else {
            return Ok(());
        };
        if !journal.clean_exit {
            journal.clean_exit = true;
            self.save(&journal)?;
        }
        Ok(())
    }

    fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
        StateJournal::load_with_recovery(&self.path)
            .map_err(|e| PlatformError::OperationFailed(format!("journal recovery error: {e}")))
    }

    fn recover_orphaned_icons(&self) -> Result<(), PlatformError> {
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
        Ok(())
    }

    fn restore_defaults(&self) -> Result<(), PlatformError> {
        let _attachment = ensure_default_desktop_on_current_thread()?;
        match self.load_recoverable()? {
            JournalRecovery::Loaded(mut journal) => self.apply_journal_restore(&mut journal),
            JournalRecovery::RecoveredFromBackup {
                mut journal,
                quarantined_primary,
            } => {
                tracing::warn!(
                    quarantined = ?quarantined_primary,
                    path = %self.path.display(),
                    "recovered journal from .bak before restoring defaults"
                );
                self.apply_journal_restore(&mut journal)
            }
            JournalRecovery::CorruptQuarantined { quarantined_paths } => {
                tracing::warn!(
                    quarantined = ?quarantined_paths,
                    path = %self.path.display(),
                    "quarantined corrupt journal(s); running orphaned icon recovery"
                );
                self.recover_orphaned_icons()
            }
            JournalRecovery::Missing => self.recover_orphaned_icons(),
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

fn restore_icons_with_explorer_settle() -> Result<(), PlatformError> {
    let deadline = Instant::now() + Duration::from_millis(2000);
    loop {
        match read_desktop_icon_state() {
            Ok(current) if current.defview_visible && current.listview_visible => return Ok(()),
            Ok(_) => match set_desktop_icons_visible(true) {
                Ok(()) => return Ok(()),
                Err(err) if Instant::now() < deadline => {
                    tracing::debug!(error = %err, "retrying icon restore while Explorer settles");
                }
                Err(err) => return Err(err),
            },
            Err(err) if Instant::now() < deadline => {
                tracing::debug!(error = %err, "waiting for Explorer shell hierarchy to settle");
            }
            Err(err) => return Err(err),
        }
        let _ = crate::desktop_window_state::wait_idle_pumping_messages(Duration::from_millis(50));
    }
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
