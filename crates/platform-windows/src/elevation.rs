//! Standard-user elevation checks and safe shell-token de-elevation.
//!
//! Deskr strictly targets standard-user (`asInvoker` / Medium-IL) execution so IPC pipes,
//! shell integration, drag-and-drop, and Explorer XAML styling all share the user's normal
//! desktop session. If a user accidentally launches an executable via "Run as administrator",
//! `try_relaunch_unelevated` relaunches it cleanly under Explorer's non-elevated primary token.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenPrimary,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_PROCESS_LOGON_FLAGS, CreateProcessWithTokenW, GetCurrentProcess,
    OpenProcess, OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    STARTF_FORCEOFFFEEDBACK, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
use windows::core::{PCWSTR, PWSTR};

use crate::package_identity::{is_store_packaged, strip_verbatim_prefix};

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned Win32 kernel handle closed once on drop.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Returns `true` when the active process token is elevated (High Integrity / Administrator).
#[must_use]
pub fn is_current_process_elevated() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `token` receives the opened handle.
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_ok();
    if !ok || token.is_invalid() {
        return false;
    }
    let guard = OwnedHandle(token);
    query_token_elevated(guard.0).unwrap_or(false)
}

/// Returns whether the active Windows shell (`explorer.exe`) process is elevated, if inspectable.
#[must_use]
pub fn is_shell_process_elevated() -> Option<bool> {
    let pid = query_shell_process_id()?;
    // SAFETY: `pid` is the live shell process ID; read-only query access is requested.
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let proc_guard = OwnedHandle(proc_handle);
    let mut token = HANDLE::default();
    // SAFETY: `proc_guard.0` is an open handle with `PROCESS_QUERY_LIMITED_INFORMATION`.
    unsafe { OpenProcessToken(proc_guard.0, TOKEN_QUERY, &mut token) }.ok()?;
    let tok_guard = OwnedHandle(token);
    query_token_elevated(tok_guard.0)
}

/// If running elevated on a split-token UAC session, relaunches the current executable under the
/// non-elevated Windows shell (`explorer.exe`) token so Deskr runs as a standard user.
///
/// Returns `Ok(true)` when a clean non-elevated process was spawned (caller should exit cleanly),
/// or `Ok(false)` when already standard-user, packaged in MSIX, or shell itself is elevated.
pub fn try_relaunch_unelevated(args: &[String]) -> Result<bool, PlatformError> {
    if !should_attempt_deelevation() {
        return Ok(false);
    }
    let exe = std::env::current_exe()
        .map(|p| strip_verbatim_prefix(&p))
        .map_err(|e| PlatformError::OperationFailed(format!("current_exe failed: {e}")))?;
    let primary_token = duplicate_non_elevated_shell_token()?;
    let Some(token) = primary_token else {
        return Ok(false);
    };
    spawn_with_primary_token(token.0, &exe, args)?;
    Ok(true)
}

fn should_attempt_deelevation() -> bool {
    if !is_current_process_elevated() || is_store_packaged() {
        return false;
    }
    if std::env::var_os("DESKR_ALLOW_ELEVATED").is_some_and(|v| v == "1")
        || std::env::var_os("DESKR_TEST_HEADLESS_DESKTOP").is_some_and(|v| v == "1")
    {
        return false;
    }
    is_shell_process_elevated() == Some(false)
}

fn query_shell_process_id() -> Option<u32> {
    // SAFETY: `GetShellWindow` has no preconditions and returns null when no shell is active.
    let hwnd = unsafe { GetShellWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `hwnd` is non-null and `pid` is a valid writable `u32`.
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

fn query_token_elevated(token: HANDLE) -> Option<bool> {
    let mut info = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let size = std::mem::size_of::<TOKEN_ELEVATION>() as u32;
    // SAFETY: `info` is sized to `TOKEN_ELEVATION` matching `TokenElevation`.
    unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut info).cast()),
            size,
            &mut returned,
        )
    }
    .ok()?;
    Some(info.TokenIsElevated != 0)
}

fn duplicate_non_elevated_shell_token() -> Result<Option<OwnedHandle>, PlatformError> {
    let Some(pid) = query_shell_process_id() else {
        return Ok(None);
    };
    // SAFETY: Opening Explorer with query-limited rights is valid from an elevated process.
    let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .map_err(|e| PlatformError::OperationFailed(format!("OpenProcess(shell) failed: {e}")))?;
    let proc_guard = OwnedHandle(proc_handle);

    let mut shell_token = HANDLE::default();
    // SAFETY: `proc_guard.0` is a valid process handle; requesting query + duplicate rights.
    unsafe {
        OpenProcessToken(
            proc_guard.0,
            TOKEN_DUPLICATE | TOKEN_QUERY,
            &mut shell_token,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("OpenProcessToken(shell) failed: {e}")))?;
    let shell_guard = OwnedHandle(shell_token);
    if query_token_elevated(shell_guard.0) != Some(false) {
        return Ok(None);
    }

    let mut primary = HANDLE::default();
    let desired = TOKEN_QUERY | TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY;
    // SAFETY: `shell_guard.0` has `TOKEN_DUPLICATE` and `primary` receives the new primary token.
    unsafe {
        DuplicateTokenEx(
            shell_guard.0,
            desired,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("DuplicateTokenEx failed: {e}")))?;
    Ok(Some(OwnedHandle(primary)))
}

fn spawn_with_primary_token(
    token: HANDLE,
    exe: &Path,
    args: &[String],
) -> Result<(), PlatformError> {
    let app_w = encode_wide_nul(exe.as_os_str());
    let mut cmdline = encode_cmdline(exe, args);
    let cwd_w = exe
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| encode_wide_nul(p.as_os_str()));
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_FORCEOFFFEEDBACK,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    let cwd_ptr = cwd_w
        .as_ref()
        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));

    // SAFETY: `token` is a duplicated primary token; string buffers and `pi` remain valid for the call.
    unsafe {
        CreateProcessWithTokenW(
            token,
            CREATE_PROCESS_LOGON_FLAGS(0),
            PCWSTR(app_w.as_ptr()),
            Some(PWSTR(cmdline.as_mut_ptr())),
            CREATE_NO_WINDOW,
            None,
            cwd_ptr,
            &si,
            &mut pi,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("CreateProcessWithTokenW failed: {e}")))?;

    // SAFETY: Close both process and thread handles after launching the detached unelevated process.
    let _ = unsafe { CloseHandle(pi.hThread) };
    // SAFETY: Detached child process handle no longer needed by the exiting elevated launcher.
    let _ = unsafe { CloseHandle(pi.hProcess) };
    Ok(())
}

fn encode_wide_nul(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn encode_cmdline(exe: &Path, args: &[String]) -> Vec<u16> {
    let mut full = format!("\"{}\"", exe.display());
    for arg in args {
        full.push(' ');
        if arg.contains(' ') || arg.contains('"') || arg.is_empty() {
            full.push('"');
            full.push_str(&arg.replace('"', "\\\""));
            full.push('"');
        } else {
            full.push_str(arg);
        }
    }
    encode_wide_nul(OsStr::new(&full))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevation_probe_is_safe_and_non_elevated_skips_relaunch() {
        let elevated = is_current_process_elevated();
        if !elevated {
            assert!(!should_attempt_deelevation());
            assert!(!try_relaunch_unelevated(&[]).expect("no-op"));
        }
        let encoded = encode_cmdline(Path::new(r"C:\Apps\deskr.exe"), &["--host".to_owned()]);
        let text = String::from_utf16_lossy(&encoded[..encoded.len() - 1]);
        assert_eq!(text, r#""C:\Apps\deskr.exe" --host"#);
    }
}
