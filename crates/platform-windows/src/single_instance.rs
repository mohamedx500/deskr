//! Per-user, per-session single-instance mutex (`Local\deskr-host-<sid>`).

use deskr_platform::{
    PlatformError, SingleInstanceGuard, SingleInstanceLock, SingleInstanceOutcome,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex};
use windows::core::PCWSTR;

use crate::security::{OwnedSecurityDescriptor, current_user_sid, hardened_user_sddl};

/// RAII guard owning the acquired Win32 single-instance mutex handle.
pub struct WindowsSingleInstanceGuard {
    handle: HANDLE,
}

// SAFETY: Mutex handle ownership may be transferred across threads before `Drop` closes it.
unsafe impl Send for WindowsSingleInstanceGuard {}

impl SingleInstanceGuard for WindowsSingleInstanceGuard {}

impl Drop for WindowsSingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` is owned by this guard (`CreateMutexW` succeeded as initial owner).
            let _ = unsafe { ReleaseMutex(self.handle) };
            // SAFETY: `self.handle` is closed once on drop.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Win32 `CreateMutexW` implementation of [`SingleInstanceLock`] using user-SID SDDL ACL.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsSingleInstanceLock;

impl SingleInstanceLock for WindowsSingleInstanceLock {
    fn try_acquire(&self, name: &str) -> Result<SingleInstanceOutcome, PlatformError> {
        let sid = current_user_sid()?;
        let sddl = hardened_user_sddl(&sid);
        let sd = OwnedSecurityDescriptor::from_sddl(&sddl)?;
        let sa = sd.security_attributes();
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();

        // SAFETY: `sa` points to a live `OwnedSecurityDescriptor` for this call and `wide` is NUL-terminated.
        let handle = unsafe { CreateMutexW(Some(&sa), true, PCWSTR(wide.as_ptr())) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateMutexW({name}): {e}")))?;
        // SAFETY: `GetLastError` inspects whether `CreateMutexW` opened an existing mutex.
        let last_err = unsafe { GetLastError() };
        if last_err == ERROR_ALREADY_EXISTS {
            // SAFETY: Duplicate handle is closed immediately so the second instance retains no lock.
            let _ = unsafe { CloseHandle(handle) };
            return Ok(SingleInstanceOutcome::AlreadyRunning);
        }

        Ok(SingleInstanceOutcome::Acquired(Box::new(
            WindowsSingleInstanceGuard { handle },
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_mutex_blocks_duplicate_until_dropped() {
        let lock = WindowsSingleInstanceLock;
        let name = format!("Local\\deskr-test-mutex-{}", std::process::id());
        let first = lock.try_acquire(&name).expect("first acquire");
        assert!(matches!(first, SingleInstanceOutcome::Acquired(_)));

        let second = lock.try_acquire(&name).expect("second acquire");
        assert!(matches!(second, SingleInstanceOutcome::AlreadyRunning));

        drop(first);
        let third = lock.try_acquire(&name).expect("re-acquire after drop");
        assert!(matches!(third, SingleInstanceOutcome::Acquired(_)));
    }
}
