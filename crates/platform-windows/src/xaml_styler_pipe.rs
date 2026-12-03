//! Host-side Win32 Named Pipe transport, AppContainer DLL staging, and documented
//! `Windows.UI.Xaml.dll!InitializeXamlDiagnosticsEx` attach helper for `deskr_xaml_styler.dll`.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    STILL_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    ReadFile, WriteFile,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{GUID, HRESULT, PCWSTR, s, w};

use crate::security::{OwnedSecurityDescriptor, current_user_sid};

/// Deskr XAML Diagnostics TAP CLSID matching `apps/xaml-styler/src/xaml_om.rs`.
const CLSID_DESKR_XAML_TAP: GUID = GUID::from_u128(0xd5e4c91a_7b2f_4f4e_9a1d_8e3b5c7f2041);
const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Owned Win32 Named Pipe server handle closed automatically on drop.
pub(crate) struct XamlPipeServer(pub(crate) HANDLE);

// SAFETY: Exclusively owned Win32 pipe handle.
unsafe impl Send for XamlPipeServer {}

impl Drop for XamlPipeServer {
    fn drop(&mut self) {
        if !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: Closes owned Named Pipe server handle once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Locates `deskr_xaml_styler.dll` beside `deskr.exe` (or dev workspace build dirs).
pub(crate) fn locate_xaml_styler_dll() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("deskr_xaml_styler.dll"));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            candidates.push(root.join("apps").join("xaml-styler").join("target").join("release").join("deskr_xaml_styler.dll"));
            candidates.push(root.join("apps").join("xaml-styler").join("target").join("debug").join("deskr_xaml_styler.dll"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Copies `src_dll` into `<data_dir>/runtime/deskr_xaml_styler.dll` and grants `ALL APPLICATION PACKAGES`
/// (`*S-1-15-2-1:(RX)`) so AppContainer `StartMenuExperienceHost.exe` can load it cleanly.
pub(crate) fn stage_xaml_styler_dll(src_dll: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let runtime_dir = data_dir.join("runtime");
    std::fs::create_dir_all(&runtime_dir)
        .map_err(|e| format!("create {}: {e}", runtime_dir.display()))?;
    let dst = runtime_dir.join("deskr_xaml_styler.dll");
    let same = match (std::fs::read(src_dll), std::fs::read(&dst)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    let final_path = if same {
        dst
    } else {
        match std::fs::copy(src_dll, &dst) {
            Ok(_) => dst,
            Err(_) => {
                let ver = runtime_dir.join(format!("deskr_xaml_styler-{}.dll", std::process::id()));
                std::fs::copy(src_dll, &ver)
                    .map_err(|e| format!("copy DLL to {}: {e}", ver.display()))?;
                ver
            }
        }
    };
    let _ = Command::new("icacls")
        .arg(&runtime_dir)
        .args(["/grant", "*S-1-15-2-1:(OI)(CI)(RX)", "/Q"])
        .output();
    let _ = Command::new("icacls")
        .arg(&final_path)
        .args(["/grant", "*S-1-15-2-1:(RX)", "/Q"])
        .output();
    prune_stale_runtime_dlls(&runtime_dir, &final_path);
    Ok(final_path)
}

fn prune_stale_runtime_dlls(runtime_dir: &Path, keep: &Path) {
    let Ok(rd) = std::fs::read_dir(runtime_dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p == keep { continue; }
        if let Some(name) = p.file_name().and_then(|n| n.to_str())
            && (name.starts_with("deskr_xaml_styler-") || name.starts_with("deskr-xaml-styler-"))
            && name.ends_with(".dll")
        {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Returns the PID owning the current foreground window, if any.
pub(crate) fn foreground_window_pid() -> Option<u32> {
    // SAFETY: Queries the current foreground HWND.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: Queries owning PID of a live HWND.
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    (pid != 0).then_some(pid)
}

/// Lists PIDs in the current Windows session matching `exe_name` (case-insensitive).
pub(crate) fn find_session_pids_by_name(exe_name: &str) -> Vec<u32> {
    // SAFETY: Queries current process ID and session ID.
    let my_pid = unsafe { GetCurrentProcessId() };
    let mut my_sess = 0u32;
    // SAFETY: Queries session ID of current process.
    let _ = unsafe { ProcessIdToSessionId(my_pid, &raw mut my_sess) };
    // SAFETY: Creates ToolHelp process list snapshot.
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut out = Vec::new();
    // SAFETY: Iterates process entries in snapshot.
    if unsafe { Process32FirstW(snap, &raw mut entry) }.is_ok() {
        loop {
            let nul = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
            if name.eq_ignore_ascii_case(exe_name) {
                let mut sess = u32::MAX;
                // SAFETY: Queries session ID of candidate shell process.
                if unsafe { ProcessIdToSessionId(entry.th32ProcessID, &raw mut sess) }.is_ok()
                    && sess == my_sess
                {
                    out.push(entry.th32ProcessID);
                }
            }
            // SAFETY: Advances to next process entry.
            if unsafe { Process32NextW(snap, &raw mut entry) }.is_err() {
                break;
            }
        }
    }
    // SAFETY: Closes ToolHelp snapshot handle.
    let _ = unsafe { CloseHandle(snap) };
    out
}

/// Checks whether OS process `pid` is still alive.
pub(crate) fn is_pid_alive(pid: u32) -> bool {
    // SAFETY: Opens limited query handle to inspect process exit code.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let mut code = 0u32;
    // SAFETY: Queries process exit code from valid process handle.
    let alive = unsafe { GetExitCodeProcess(h, &raw mut code) }.is_ok()
        && code == STILL_ACTIVE.0 as u32;
    // SAFETY: Closes opened process handle.
    let _ = unsafe { CloseHandle(h) };
    alive
}

/// Attaches `staged_dll` to `pid` via documented `InitializeXamlDiagnosticsEx` and returns the authenticated pipe.
pub(crate) fn attach_xaml_session(
    pid: u32,
    target_kind: &str,
    staged_dll: &Path,
) -> Result<XamlPipeServer, String> {
    let sid = current_user_sid().map_err(|e| e.to_string())?;
    let token = make_session_token(pid);
    let pipe_name = format!(r"\\.\pipe\deskr-xaml-{sid}-{target_kind}-{pid}-{}-v1", &token[..8]);
    let pipe = create_appcontainer_pipe(&pipe_name, &sid)?;
    let init_json = serde_json::json!({
        "pipe_name": pipe_name,
        "session_token": token,
        "target_kind": target_kind,
    })
    .to_string();
    let pipe_raw = pipe.0.0 as usize;
    let accept = std::thread::spawn(move || -> Result<(), String> {
        let h = HANDLE(pipe_raw as *mut c_void);
        // SAFETY: Waits for TAP DLL to connect to our Named Pipe server.
        match unsafe { ConnectNamedPipe(h, None) } {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
            Err(e) => Err(format!("ConnectNamedPipe: {e}")),
        }
    });
    let dll_str = staged_dll.to_string_lossy().into_owned();
    let mut attached = false;
    let mut last_hr = HRESULT(0);
    for i in 1..=16 {
        let ep = format!("VisualDiagConnection{i}");
        match call_init_xaml_diag(&ep, pid, &dll_str, &init_json) {
            Ok(()) => {
                attached = true;
                break;
            }
            Err(hr) => last_hr = hr,
        }
    }
    if !attached {
        poke_pipe(&pipe_name);
        let _ = accept.join();
        return Err(format!(
            "InitializeXamlDiagnosticsEx({target_kind}, pid={pid}) hr=0x{:08X}",
            last_hr.0 as u32
        ));
    }
    accept.join().map_err(|_| "accept thread panic".to_owned())??;
    let hello = read_json_frame(pipe.0)?;
    if hello.get("session_token").and_then(Value::as_str) != Some(token.as_str()) {
        return Err("XAML TAP session token mismatch".to_owned());
    }
    Ok(pipe)
}

/// Sends a JSON command to `deskr_xaml_styler.dll` and reads its JSON response.
pub(crate) fn send_xaml_json(pipe: &XamlPipeServer, cmd: &Value) -> Result<Value, String> {
    write_json_frame(pipe.0, cmd)?;
    read_json_frame(pipe.0)
}

fn create_appcontainer_pipe(pipe_name: &str, sid: &str) -> Result<XamlPipeServer, String> {
    let sddl = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})(A;;GRGW;;;AC)S:(ML;;NW;;;LW)");
    let sd = OwnedSecurityDescriptor::from_sddl(&sddl).map_err(|e| e.to_string())?;
    let sa = sd.security_attributes();
    let wide = to_wide(pipe_name);
    // SAFETY: `sa` borrows live `sd` and `wide` is NUL-terminated UTF-16.
    let h = unsafe {
        CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            PIPE_ACCESS_DUPLEX,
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
    Ok(XamlPipeServer(h))
}

// SAFETY: Function pointer type matching Windows SDK `xamlOM.h` `InitializeXamlDiagnosticsEx`.
type FnInitXamlDiagEx = unsafe extern "system" fn(
    *const u16,
    u32,
    *const u16,
    *const u16,
    GUID,
    *const u16,
) -> HRESULT;

fn call_init_xaml_diag(ep: &str, pid: u32, dll_path: &str, init_data: &str) -> Result<(), HRESULT> {
    // SAFETY: Loads documented system DLL `Windows.UI.Xaml.dll`.
    let module = unsafe { LoadLibraryW(w!("Windows.UI.Xaml.dll")) }.map_err(|e| e.code())?;
    // SAFETY: Resolves documented `InitializeXamlDiagnosticsEx` export.
    let proc_addr = unsafe { GetProcAddress(module, s!("InitializeXamlDiagnosticsEx")) }
        .ok_or(HRESULT(-2147024769))?;
    // SAFETY: Exact `xamlOM.h` signature for `InitializeXamlDiagnosticsEx`.
    let func: FnInitXamlDiagEx = unsafe { std::mem::transmute(proc_addr) };
    let ep_w = to_wide(ep);
    let empty_w = to_wide("");
    let dll_w = to_wide(dll_path);
    let data_w = to_wide(init_data);
    // SAFETY: All NUL-terminated UTF-16 buffers outlive the synchronous call.
    let hr = unsafe {
        func(ep_w.as_ptr(), pid, empty_w.as_ptr(), dll_w.as_ptr(), CLSID_DESKR_XAML_TAP, data_w.as_ptr())
    };
    if hr.is_ok() { Ok(()) } else { Err(hr) }
}

fn poke_pipe(pipe_name: &str) {
    let w = to_wide(pipe_name);
    // SAFETY: Opens own pipe briefly to wake blocked `ConnectNamedPipe`.
    if let Ok(h) = unsafe {
        CreateFileW(PCWSTR(w.as_ptr()), GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
    } {
        // SAFETY: Immediately closes temporary wake handle.
        let _ = unsafe { CloseHandle(h) };
    }
}

fn write_json_frame(h: HANDLE, msg: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(msg).map_err(|e| format!("encode json: {e}"))?;
    if bytes.len() > MAX_FRAME_BYTES {
        return Err("frame too large".to_owned());
    }
    write_all(h, &(bytes.len() as u32).to_le_bytes())?;
    write_all(h, &bytes)
}

fn read_json_frame(h: HANDLE) -> Result<Value, String> {
    let mut len_buf = [0u8; 4];
    read_exact(h, &mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(format!("invalid frame length {len}"));
    }
    let mut buf = vec![0u8; len];
    read_exact(h, &mut buf)?;
    serde_json::from_slice(&buf).map_err(|e| format!("decode json: {e}"))
}

fn write_all(h: HANDLE, mut buf: &[u8]) -> Result<(), String> {
    while !buf.is_empty() {
        let mut n = 0u32;
        // SAFETY: `h` is an open Named Pipe handle and `buf` is valid for reads.
        unsafe { WriteFile(h, Some(buf), Some(&raw mut n), None) }.map_err(|e| format!("WriteFile: {e}"))?;
        if n == 0 { return Err("WriteFile 0 bytes".to_owned()); }
        buf = &buf[n as usize..];
    }
    Ok(())
}

fn read_exact(h: HANDLE, mut buf: &mut [u8]) -> Result<(), String> {
    while !buf.is_empty() {
        let mut n = 0u32;
        // SAFETY: `h` is an open Named Pipe handle and `buf` is valid for writes.
        unsafe { ReadFile(h, Some(buf), Some(&raw mut n), None) }.map_err(|e| format!("ReadFile: {e}"))?;
        if n == 0 { return Err("pipe EOF".to_owned()); }
        buf = &mut buf[n as usize..];
    }
    Ok(())
}

fn make_session_token(pid: u32) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos());
    let mix = nanos ^ (u128::from(pid).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    format!("{mix:032x}")
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
