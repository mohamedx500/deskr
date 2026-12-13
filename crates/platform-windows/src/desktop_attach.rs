//! Thread desktop attachment and child-process launch on `WinSta0\Default`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, DESKTOP_CREATEWINDOW,
    DESKTOP_ENUMERATE, DESKTOP_READOBJECTS, DESKTOP_WRITEOBJECTS, GetThreadDesktop,
    GetUserObjectInformationW, HDESK, OpenDesktopW, SetThreadDesktop, UOI_NAME,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetCurrentThreadId, GetExitCodeProcess, INFINITE,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, STARTF_FORCEOFFFEEDBACK, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::package_identity::strip_verbatim_prefix;

/// RAII guard restoring the original thread desktop when dropped.
pub struct DesktopAttachment {
    original: Option<HDESK>,
    attached: Option<HDESK>,
    desktop_name: String,
}

impl DesktopAttachment {
    /// Returns the active desktop name of the current thread after attachment.
    #[must_use]
    pub fn desktop_name(&self) -> &str {
        &self.desktop_name
    }
}

impl Drop for DesktopAttachment {
    fn drop(&mut self) {
        if let Some(orig) = self.original {
            // SAFETY: `orig` was obtained from `GetThreadDesktop` on this thread and remains valid.
            let _ = unsafe { SetThreadDesktop(orig) };
        }
        if let Some(handle) = self.attached.take() {
            // SAFETY: `handle` is an owned desktop handle no longer bound to the current thread.
            let _ = unsafe { CloseDesktop(handle) };
        }
    }
}

/// Returns the desktop object name (`"Default"`, `"exebox-..."`, etc.) of the calling thread.
pub fn current_thread_desktop_name() -> Result<String, PlatformError> {
    // SAFETY: `GetCurrentThreadId` and `GetThreadDesktop` have no pointer preconditions.
    let desk = unsafe { GetThreadDesktop(GetCurrentThreadId()) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetThreadDesktop failed: {e}")))?;
    let mut buf = vec![0u16; 256];
    let mut needed = 0u32;
    let byte_len = u32::try_from(buf.len() * std::mem::size_of::<u16>())
        .map_err(|e| PlatformError::OperationFailed(format!("buffer size overflow: {e}")))?;
    // SAFETY: `buf` is a writable UTF-16 buffer of `byte_len` bytes and `needed` is valid.
    unsafe {
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast()),
            byte_len,
            Some(&mut needed),
        )
    }
    .map_err(|e| {
        PlatformError::OperationFailed(format!("GetUserObjectInformationW failed: {e}"))
    })?;

    let utf16_len = (needed as usize / 2).min(buf.len());
    let end = buf[..utf16_len]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(utf16_len);
    Ok(String::from_utf16_lossy(&buf[..end]))
}

/// Ensures the current thread is attached to `WinSta0\Default`.
///
/// Must be called on a clean thread before creating any `HWND` or installing hooks.
pub fn ensure_default_desktop_on_current_thread() -> Result<DesktopAttachment, PlatformError> {
    let current = current_thread_desktop_name()?;
    if current.eq_ignore_ascii_case("Default") {
        return Ok(DesktopAttachment {
            original: None,
            attached: None,
            desktop_name: current,
        });
    }

    // SAFETY: `GetCurrentThreadId` and `GetThreadDesktop` have no pointer preconditions.
    let orig = unsafe { GetThreadDesktop(GetCurrentThreadId()) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetThreadDesktop failed: {e}")))?;
    let access = DESKTOP_ACCESS_FLAGS(
        DESKTOP_READOBJECTS.0
            | DESKTOP_WRITEOBJECTS.0
            | DESKTOP_CREATEWINDOW.0
            | DESKTOP_ENUMERATE.0,
    );
    let flags = DESKTOP_CONTROL_FLAGS(0);
    // SAFETY: `"Default"` is a static null-terminated UTF-16 literal; flags and access are valid.
    let desk_res = unsafe { OpenDesktopW(w!("Default"), flags, false, access.0) };
    let default_desk = desk_res.map_err(|e| {
        PlatformError::OperationFailed(format!("OpenDesktopW(Default) failed: {e}"))
    })?;
    // SAFETY: `default_desk` is a valid `HDESK` opened for this thread's WindowStation.
    if let Err(err) = unsafe { SetThreadDesktop(default_desk) } {
        // SAFETY: `default_desk` failed to attach and is closed immediately to avoid leaking.
        let _ = unsafe { CloseDesktop(default_desk) };
        return Err(PlatformError::OperationFailed(format!(
            "SetThreadDesktop(Default) failed: {err}"
        )));
    }

    let mut guard = DesktopAttachment {
        original: Some(orig),
        attached: Some(default_desk),
        desktop_name: String::new(),
    };
    guard.desktop_name = current_thread_desktop_name()?;
    Ok(guard)
}

/// Handle to a child process launched explicitly on `WinSta0\Default`.
pub struct DesktopChildProcess {
    handle: HANDLE,
    pid: u32,
}

impl DesktopChildProcess {
    /// Returns the OS process ID of the spawned child process.
    #[must_use]
    pub const fn pid(&self) -> u32 {
        self.pid
    }

    /// Forcefully terminates the child process (`TerminateProcess`), simulating crash/kill.
    pub fn terminate(&self, exit_code: u32) -> Result<(), PlatformError> {
        // SAFETY: `self.handle` is an open process handle with `PROCESS_TERMINATE` access.
        unsafe { TerminateProcess(self.handle, exit_code) }
            .map_err(|e| PlatformError::OperationFailed(format!("TerminateProcess failed: {e}")))
    }

    /// Waits up to `timeout_ms` for the child process to exit, returning `Some(exit_code)`.
    pub fn wait_timeout(&self, timeout_ms: u32) -> Result<Option<u32>, PlatformError> {
        // SAFETY: `self.handle` is a valid waitable process handle.
        let wait = unsafe { WaitForSingleObject(self.handle, timeout_ms) };
        if wait != WAIT_OBJECT_0 {
            return Ok(None);
        }
        let mut code = 0u32;
        // SAFETY: `self.handle` has `PROCESS_QUERY_LIMITED_INFORMATION` and `code` is valid.
        unsafe { GetExitCodeProcess(self.handle, &mut code) }.map_err(|e| {
            PlatformError::OperationFailed(format!("GetExitCodeProcess failed: {e}"))
        })?;
        Ok(Some(code))
    }

    /// Blocks until the child process exits and returns its exit code.
    pub fn wait(&self) -> Result<u32, PlatformError> {
        self.wait_timeout(INFINITE)?.ok_or_else(|| {
            PlatformError::OperationFailed("WaitForSingleObject(INFINITE) did not signal".into())
        })
    }
}

impl Drop for DesktopChildProcess {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` is owned by `DesktopChildProcess` and closed once on drop.
            let _ = unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Spawns `exe` with `args` attached to `WinSta0\Default` (inheriting when already on `Default`).
pub fn spawn_on_default_desktop(
    exe: &Path,
    args: &[&str],
) -> Result<DesktopChildProcess, PlatformError> {
    let clean_exe = strip_verbatim_prefix(exe);
    let already_default =
        current_thread_desktop_name().is_ok_and(|name| name.eq_ignore_ascii_case("Default"));
    let explicit_desktop = !already_default;
    match try_create_process(&clean_exe, args, explicit_desktop, CREATE_NO_WINDOW) {
        Ok(child) => Ok(child),
        Err(first_err) if is_access_denied_error(&first_err) => {
            try_create_process(&clean_exe, args, false, PROCESS_CREATION_FLAGS(0)).map_err(
                |retry_err| {
                    PlatformError::OperationFailed(format!(
                        "CreateProcessW failed for '{}': {first_err} (fallback retry: {retry_err})",
                        clean_exe.display()
                    ))
                },
            )
        }
        Err(err) => Err(PlatformError::OperationFailed(format!(
            "CreateProcessW failed for '{}': {err}",
            clean_exe.display()
        ))),
    }
}

fn try_create_process(
    exe: &Path,
    args: &[&str],
    explicit_default_desktop: bool,
    flags: PROCESS_CREATION_FLAGS,
) -> Result<DesktopChildProcess, windows::core::Error> {
    let app_w = encode_wide_nul(exe.as_os_str());
    let mut cmdline = encode_cmdline(exe, args);
    let cwd_w = exe
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| encode_wide_nul(p.as_os_str()));
    let mut desktop_w =
        explicit_default_desktop.then(|| encode_wide_nul(OsStr::new(r"WinSta0\Default")));
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desktop_w
            .as_mut()
            .map_or(PWSTR::null(), |buf| PWSTR(buf.as_mut_ptr())),
        dwFlags: STARTF_FORCEOFFFEEDBACK,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    let _access_hint = PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
    let cwd_ptr = cwd_w
        .as_ref()
        .map_or(PCWSTR::null(), |buf| PCWSTR(buf.as_ptr()));

    // SAFETY: `app_w`, `cmdline`, `cwd_ptr`, `si.lpDesktop`, and `pi` point to valid buffers.
    unsafe {
        CreateProcessW(
            PCWSTR(app_w.as_ptr()),
            Some(PWSTR(cmdline.as_mut_ptr())),
            None,
            None,
            false,
            flags,
            None,
            cwd_ptr,
            &si,
            &mut pi,
        )
    }?;

    // SAFETY: `pi.hThread` is no longer needed; `pi.hProcess` ownership transfers to struct.
    let _ = unsafe { CloseHandle(pi.hThread) };
    Ok(DesktopChildProcess {
        handle: pi.hProcess,
        pid: pi.dwProcessId,
    })
}

fn is_access_denied_error(err: &windows::core::Error) -> bool {
    let code = err.code().0 as u32;
    matches!(code, 0x8007_0005 | 0xC007_0005 | 0x0000_0005)
}

fn encode_wide_nul(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn encode_cmdline(exe: &Path, args: &[&str]) -> Vec<u16> {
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
