//! Cross-process Win32 named mutex serializing `journal.json` reads, writes, and crash replay.
//!
//! Explicitly treats `WAIT_ABANDONED` as valid lock acquisition so `--guard` or startup self-heal
//! never stalls if `--host` is terminated via Task Manager (`TerminateProcess`) mid-write.

use std::path::Path;

use deskr_core::normalize_path_key;
use deskr_platform::{PlatformError, SingleInstanceGuard};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::PCWSTR;

use crate::security::{OwnedSecurityDescriptor, current_user_sid, hardened_user_sddl};

const LOCK_WAIT_TIMEOUT_MS: u32 = 5_000;

/// RAII cross-process Win32 journal mutex guard.
pub struct WindowsJournalLock {
    handle: HANDLE,
    acquired_abandoned: bool,
}

// SAFETY: Handle ownership may be returned behind `Box<dyn SingleInstanceGuard>`.
unsafe impl Send for WindowsJournalLock {}

impl SingleInstanceGuard for WindowsJournalLock {}

impl WindowsJournalLock {
    /// Acquires the cross-process Win32 journal mutex for `journal_path`.
    pub fn acquire(journal_path: &Path) -> Result<Self, PlatformError> {
        let name = journal_mutex_name(journal_path)?;
        Self::acquire_named(&name, LOCK_WAIT_TIMEOUT_MS)
    }

    /// Acquires a named Win32 mutex with current-user SDDL, handling `WAIT_ABANDONED` safely.
    pub fn acquire_named(name: &str, timeout_ms: u32) -> Result<Self, PlatformError> {
        let sid = current_user_sid()?;
        let sddl = hardened_user_sddl(&sid);
        let sd = OwnedSecurityDescriptor::from_sddl(&sddl)?;
        let sa = sd.security_attributes();
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

        // SAFETY: `sa` references a live `OwnedSecurityDescriptor` and `wide` is NUL-terminated.
        let handle = unsafe { CreateMutexW(Some(&sa), false, PCWSTR(wide.as_ptr())) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateMutexW({name}): {e}")))?;

        // SAFETY: `handle` is an open Win32 mutex handle owned by this function.
        let wait_rc = unsafe { WaitForSingleObject(handle, timeout_ms) };
        if wait_rc == WAIT_OBJECT_0 {
            return Ok(Self {
                handle,
                acquired_abandoned: false,
            });
        }
        if wait_rc == WAIT_ABANDONED {
            tracing::warn!(
                mutex = name,
                "acquired abandoned journal mutex (previous owner terminated abnormally)"
            );
            return Ok(Self {
                handle,
                acquired_abandoned: true,
            });
        }

        // SAFETY: Closing non-acquired mutex handle on timeout/failure.
        let _ = unsafe { CloseHandle(handle) };
        Err(PlatformError::OperationFailed(format!(
            "WaitForSingleObject({name}) returned {}",
            wait_rc.0
        )))
    }

    /// Returns `true` when the mutex was acquired via `WAIT_ABANDONED`.
    #[must_use]
    pub const fn was_abandoned(&self) -> bool {
        self.acquired_abandoned
    }
}

impl Drop for WindowsJournalLock {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: This guard acquired mutex ownership via `WAIT_OBJECT_0` or `WAIT_ABANDONED`.
            let _ = unsafe { ReleaseMutex(self.handle) };
            // SAFETY: Handle is closed exactly once on drop.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Computes a deterministic per-user, per-journal-path Win32 mutex name under `Local\`.
pub fn journal_mutex_name(journal_path: &Path) -> Result<String, PlatformError> {
    let sid = current_user_sid()?;
    let norm = normalize_path_key(&journal_path.to_string_lossy());
    let hash = fnv1a_64(norm.as_bytes());
    Ok(format!("Local\\deskr-jlock-{sid}-{hash:016x}"))
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub(crate) fn restore_non_icon_snapshots(
    journal: &mut deskr_core::StateJournal,
    headless: bool,
) -> Result<(), PlatformError> {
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
    if !headless {
        crate::shell_context_menu::cleanup_registered_desktop_menu();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[test]
    fn journal_lock_serializes_threads_and_recovers_from_wait_abandoned() {
        let name = format!("Local\\deskr-test-jlock-{}", std::process::id());

        // 1. Mutual exclusion across threads.
        let first = WindowsJournalLock::acquire_named(&name, 2_000);
        assert!(first.is_ok());
        let Ok(first_guard) = first else { return };
        assert!(!first_guard.was_abandoned());

        let acquired_by_peer = Arc::new(AtomicBool::new(false));
        let peer_flag = Arc::clone(&acquired_by_peer);
        let peer_name = name.clone();
        let peer = std::thread::spawn(move || {
            let guard = WindowsJournalLock::acquire_named(&peer_name, 2_000);
            assert!(guard.is_ok());
            peer_flag.store(true, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(60));
        assert!(!acquired_by_peer.load(Ordering::SeqCst));
        drop(first_guard);
        assert!(peer.join().is_ok());
        assert!(acquired_by_peer.load(Ordering::SeqCst));

        // 2. Simulate forced termination while holding lock -> WAIT_ABANDONED recovery.
        let abandoned_name = format!("Local\\deskr-test-jlock-abandoned-{}", std::process::id());
        let holder_name = abandoned_name.clone();
        let holder = std::thread::spawn(move || {
            if let Ok(lock) = WindowsJournalLock::acquire_named(&holder_name, 2_000) {
                // Intentionally leak mutex handle on thread exit to trigger OS WAIT_ABANDONED.
                std::mem::forget(lock);
            }
        });
        assert!(holder.join().is_ok());

        let recovered = WindowsJournalLock::acquire_named(&abandoned_name, 2_000);
        assert!(recovered.is_ok());
        if let Ok(lock) = recovered {
            assert!(lock.was_abandoned());
            drop(lock);
        }

        // Subsequent clean acquire reports WAIT_OBJECT_0 (not abandoned).
        let clean = WindowsJournalLock::acquire_named(&abandoned_name, 2_000);
        assert!(clean.is_ok());
        if let Ok(lock) = clean {
            assert!(!lock.was_abandoned());
        }
    }
}
