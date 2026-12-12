//! Overlapped Win32 Named Pipe framing, AppContainer ACL grants, and bounded-timeout I/O for `deskr_xaml_styler.dll`.

use std::ffi::c_void;
use std::path::Path;

use serde_json::Value;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP,
    TRUSTEE_W,
};
use windows::Win32::Security::{
    ACL, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, NO_INHERITANCE, OBJECT_INHERIT_ACE,
    PSECURITY_DESCRIPTOR, PSID,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_OVERLAPPED, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, PIPE_ACCESS_DUPLEX, ReadFile,
    WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResultEx, OVERLAPPED};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{WaitForMultipleObjects, WaitForSingleObject};
use windows::core::{PCWSTR, PWSTR, w};

use crate::security::OwnedSecurityDescriptor;
use crate::win32_raii::OwnedEvent;

const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const XAML_CMD_TIMEOUT_MS: u32 = 1_500;
pub(crate) const XAML_DETACH_TIMEOUT_MS: u32 = 450;

/// Owned overlapped Win32 Named Pipe server handle closed automatically on drop.
pub(crate) struct XamlPipeServer {
    pub(crate) handle: HANDLE,
    pub(crate) io_event: OwnedEvent,
}

// SAFETY: Exclusively owned Win32 overlapped pipe handle and event.
unsafe impl Send for XamlPipeServer {}

impl Drop for XamlPipeServer {
    fn drop(&mut self) {
        if !self.handle.is_invalid() && self.handle != INVALID_HANDLE_VALUE {
            // SAFETY: Cancels any stray I/O and closes owned Named Pipe server handle once.
            unsafe {
                let _ = CancelIoEx(self.handle, None);
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

pub(crate) fn create_appcontainer_pipe(
    pipe_name: &str,
    sid: &str,
) -> Result<XamlPipeServer, String> {
    let sddl = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})(A;;GRGW;;;AC)S:(ML;;NW;;;LW)");
    let sd = OwnedSecurityDescriptor::from_sddl(&sddl).map_err(|e| e.to_string())?;
    let sa = sd.security_attributes();
    let wide = to_wide(pipe_name);
    // SAFETY: `sa` borrows live `sd` and `wide` is NUL-terminated UTF-16.
    let h = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            2_000,
            Some(&raw const sa),
        )
    };
    if h.is_invalid() || h == INVALID_HANDLE_VALUE {
        return Err(format!("CreateNamedPipeW({pipe_name}) failed"));
    }
    let io_event = OwnedEvent::new_manual_reset(false).map_err(|e| {
        // SAFETY: Closes freshly created pipe handle on event creation failure.
        let _ = unsafe { CloseHandle(h) };
        e.to_string()
    })?;
    Ok(XamlPipeServer {
        handle: h,
        io_event,
    })
}

/// Sends a JSON command to `deskr_xaml_styler.dll` and reads its JSON response within `timeout_ms`.
pub(crate) fn send_xaml_json(
    pipe: &XamlPipeServer,
    cmd: &Value,
    timeout_ms: u32,
    cancel: Option<&OwnedEvent>,
) -> Result<Value, String> {
    write_json_frame(pipe, cmd, timeout_ms, cancel)?;
    read_json_frame(pipe, timeout_ms, cancel)
}

pub(crate) fn is_canceled(cancel: Option<&OwnedEvent>) -> bool {
    let Some(ev) = cancel else { return false };
    // SAFETY: Non-blocking poll of manual-reset cancel event.
    unsafe { WaitForSingleObject(ev.raw(), 0) == WAIT_OBJECT_0 }
}

pub(crate) fn cancel_overlapped(h: HANDLE, ov: &mut OVERLAPPED) {
    // SAFETY: Cancels pending overlapped operation before draining completion.
    let _ = unsafe { CancelIoEx(h, Some(ov)) };
    let mut dummy = 0u32;
    // SAFETY: Ensures kernel no longer references stack `ov` before returning.
    let _ = unsafe { GetOverlappedResultEx(h, ov, &raw mut dummy, 500, false) };
}

pub(crate) fn wait_overlapped(
    h: HANDLE,
    io_ev: &OwnedEvent,
    ov: &mut OVERLAPPED,
    timeout_ms: u32,
    cancel: Option<&OwnedEvent>,
    op: &'static str,
) -> Result<u32, String> {
    let wait_rc = if let Some(cancel_ev) = cancel {
        let handles = [io_ev.raw(), cancel_ev.raw()];
        // SAFETY: Both handles are valid waitable manual-reset events.
        unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) }
    } else {
        // SAFETY: `io_ev` is a valid manual-reset event handle.
        unsafe { WaitForSingleObject(io_ev.raw(), timeout_ms) }
    };
    if wait_rc == WAIT_OBJECT_0 {
        let mut transferred = 0u32;
        // SAFETY: Overlapped operation completed; retrieve transferred byte count non-blockingly.
        unsafe { GetOverlappedResultEx(h, ov, &raw mut transferred, 0, false) }
            .map_err(|e| format!("{op} completion: {e}"))?;
        return Ok(transferred);
    }
    cancel_overlapped(h, ov);
    if wait_rc == WAIT_TIMEOUT {
        Err(format!("{op} timed out after {timeout_ms}ms"))
    } else {
        Err(format!("{op} canceled during shutdown"))
    }
}

pub(crate) fn write_json_frame(
    pipe: &XamlPipeServer,
    msg: &Value,
    timeout_ms: u32,
    cancel: Option<&OwnedEvent>,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(msg).map_err(|e| format!("encode json: {e}"))?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err("frame too large".to_owned());
    }
    write_all(
        pipe,
        &(bytes.len() as u32).to_le_bytes(),
        timeout_ms,
        cancel,
    )?;
    write_all(pipe, &bytes, timeout_ms, cancel)
}

pub(crate) fn read_json_frame(
    pipe: &XamlPipeServer,
    timeout_ms: u32,
    cancel: Option<&OwnedEvent>,
) -> Result<Value, String> {
    let mut len_buf = [0u8; 4];
    read_exact(pipe, &mut len_buf, timeout_ms, cancel)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(format!("invalid frame length {len}"));
    }
    let mut buf = vec![0u8; len];
    read_exact(pipe, &mut buf, timeout_ms, cancel)?;
    serde_json::from_slice(&buf).map_err(|e| format!("decode json: {e}"))
}

fn write_all(
    pipe: &XamlPipeServer,
    mut buf: &[u8],
    timeout_ms: u32,
    cancel: Option<&OwnedEvent>,
) -> Result<(), String> {
    while !buf.is_empty() {
        let _ = pipe.io_event.reset();
        let mut ov = OVERLAPPED {
            hEvent: pipe.io_event.raw(),
            ..Default::default()
        };
        // SAFETY: `pipe.handle` is opened with `FILE_FLAG_OVERLAPPED`; pass `None` for byte count
        // and retrieve exact transferred bytes via `GetOverlappedResultEx` per Win32 contract.
        let n = match unsafe { WriteFile(pipe.handle, Some(buf), None, Some(&raw mut ov)) } {
            Ok(()) => {
                let mut transferred = 0u32;
                // SAFETY: Synchronous overlapped completion; retrieve exact transferred byte count.
                unsafe { GetOverlappedResultEx(pipe.handle, &ov, &raw mut transferred, 0, false) }
                    .map_err(|e| format!("WriteFile completion: {e}"))?;
                transferred
            }
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => wait_overlapped(
                pipe.handle,
                &pipe.io_event,
                &mut ov,
                timeout_ms,
                cancel,
                "WriteFile",
            )?,
            Err(e) => return Err(format!("WriteFile: {e}")),
        };
        if n == 0 {
            return Err("WriteFile 0 bytes".to_owned());
        }
        buf = &buf[n as usize..];
    }
    Ok(())
}

fn read_exact(
    pipe: &XamlPipeServer,
    mut buf: &mut [u8],
    timeout_ms: u32,
    cancel: Option<&OwnedEvent>,
) -> Result<(), String> {
    while !buf.is_empty() {
        let _ = pipe.io_event.reset();
        let mut ov = OVERLAPPED {
            hEvent: pipe.io_event.raw(),
            ..Default::default()
        };
        // SAFETY: `pipe.handle` is opened with `FILE_FLAG_OVERLAPPED`; pass `None` for byte count
        // and retrieve exact transferred bytes via `GetOverlappedResultEx` per Win32 contract.
        let n = match unsafe { ReadFile(pipe.handle, Some(buf), None, Some(&raw mut ov)) } {
            Ok(()) => {
                let mut transferred = 0u32;
                // SAFETY: Synchronous overlapped completion; retrieve exact transferred byte count.
                unsafe { GetOverlappedResultEx(pipe.handle, &ov, &raw mut transferred, 0, false) }
                    .map_err(|e| format!("ReadFile completion: {e}"))?;
                transferred
            }
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => wait_overlapped(
                pipe.handle,
                &pipe.io_event,
                &mut ov,
                timeout_ms,
                cancel,
                "ReadFile",
            )?,
            Err(e) => return Err(format!("ReadFile: {e}")),
        };
        if n == 0 {
            return Err("pipe EOF".to_owned());
        }
        buf = &mut buf[n as usize..];
    }
    Ok(())
}

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct LocalAllocGuard(*mut c_void);

impl Drop for LocalAllocGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Frees Win32 `LocalAlloc` buffer returned by Security/ACL APIs.
            let _ = unsafe { LocalFree(Some(HLOCAL(self.0))) };
        }
    }
}

fn build_appcontainer_rx_ace(sid: PSID, inherit: bool) -> EXPLICIT_ACCESS_W {
    EXPLICIT_ACCESS_W {
        grfAccessPermissions: (FILE_GENERIC_READ | FILE_GENERIC_EXECUTE).0,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: if inherit {
            CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE
        } else {
            NO_INHERITANCE
        },
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: Default::default(),
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstrName: PWSTR(sid.0.cast()),
        },
    }
}

fn apply_file_dacl(path: &Path, path_w: &mut [u16], new_dacl: *mut ACL) -> Result<(), String> {
    // SAFETY: Writes updated DACL containing `S-1-15-2-1:(RX)` back to `path_w`.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            PWSTR(path_w.as_mut_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(new_dacl),
            None,
        )
    };
    if rc.0 != 0 {
        return Err(format!(
            "SetNamedSecurityInfoW({}): {}",
            path.display(),
            rc.0
        ));
    }
    Ok(())
}

/// Grants `ALL APPLICATION PACKAGES` (`S-1-15-2-1`) Read+Execute access in-process (`< 0.5 ms`).
pub(crate) fn grant_appcontainer_rx(path: &Path, inherit: bool) -> Result<(), String> {
    let mut sid = PSID::default();
    // SAFETY: Converts well-known SID string `S-1-15-2-1` into a `LocalAlloc` SID.
    unsafe { ConvertStringSidToSidW(w!("S-1-15-2-1"), &raw mut sid) }
        .map_err(|e| format!("ConvertStringSidToSidW: {e}"))?;
    let _sid_guard = LocalAllocGuard(sid.0);

    let mut path_w = to_wide(&path.to_string_lossy());
    let mut old_dacl: *mut ACL = std::ptr::null_mut();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Queries existing DACL on `path_w`; returned `sd` is freed by `_sd_guard`.
    let rc = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(path_w.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&raw mut old_dacl),
            None,
            &raw mut sd,
        )
    };
    let _sd_guard = LocalAllocGuard(sd.0);
    if rc.0 != 0 {
        return Err(format!(
            "GetNamedSecurityInfoW({}): {}",
            path.display(),
            rc.0
        ));
    }

    let ea = build_appcontainer_rx_ace(sid, inherit);
    let mut new_dacl: *mut ACL = std::ptr::null_mut();
    // SAFETY: Merges `ea` into `old_dacl`; resulting `new_dacl` is freed by `_acl_guard`.
    let rc = unsafe { SetEntriesInAclW(Some(&[ea]), Some(old_dacl), &raw mut new_dacl) };
    let _acl_guard = LocalAllocGuard(new_dacl.cast());
    if rc.0 != 0 {
        return Err(format!("SetEntriesInAclW: {}", rc.0));
    }
    apply_file_dacl(path, &mut path_w, new_dacl)
}
