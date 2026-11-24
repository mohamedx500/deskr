//! Windows `JournalStore` and zero-CPU `ProcessWatchdog` implementations.

use std::path::{Path, PathBuf};

use deskr_core::{JournalRecovery, StateJournal, default_journal_path};
use deskr_platform::{JournalStore, PlatformError, ProcessExitStatus, ProcessWatchdog};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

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

    fn apply_journal_restore(&self, journal: &mut StateJournal) -> Result<(), PlatformError> {
        if let Some(ref icons) = journal.desktop_icons
            && icons.modified_by_deskr
            && icons.original_defview_visible
        {
            let current = read_desktop_icon_state()?;
            if !current.defview_visible || !current.listview_visible {
                set_desktop_icons_visible(true)?;
            }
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
        let _attachment = ensure_default_desktop_on_current_thread()?;
        let current = read_desktop_icon_state()?;
        if current.registry_hide_icons.unwrap_or(0) == 0
            && !current.shell_hide_icons
            && (!current.defview_visible || !current.listview_visible)
        {
            set_desktop_icons_visible(true)?;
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

/// Zero-CPU process exit monitor using `OpenProcess(SYNCHRONIZE)` + `WaitForSingleObject(INFINITE)`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsProcessWatchdog;

impl ProcessWatchdog for WindowsProcessWatchdog {
    fn wait_for_process_exit(&self, pid: u32) -> Result<ProcessExitStatus, PlatformError> {
        let Some(handle) = open_process_for_wait(pid)? else {
            return Ok(ProcessExitStatus { exit_code: 1 });
        };

        // SAFETY: `handle` is an open process handle with `PROCESS_SYNCHRONIZE`.
        let wait_res = unsafe { WaitForSingleObject(handle, INFINITE) };
        let mut exit_code = 1u32;
        if wait_res == WAIT_OBJECT_0 {
            // SAFETY: `handle` may have `PROCESS_QUERY_LIMITED_INFORMATION`; error leaves `exit_code = 1`.
            let _ = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
        }
        // SAFETY: `handle` is owned by this function and closed before returning.
        let _ = unsafe { CloseHandle(handle) };

        if wait_res != WAIT_OBJECT_0 {
            return Err(PlatformError::OperationFailed(format!(
                "WaitForSingleObject(pid={pid}) returned {}",
                wait_res.0
            )));
        }
        Ok(ProcessExitStatus { exit_code })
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
