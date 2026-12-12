//! AppContainer DLL staging, shell process lookup, and documented
//! `Windows.UI.Xaml.dll!InitializeXamlDiagnosticsEx` attach helper for `deskr_xaml_styler.dll`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, STILL_ACTIVE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Pipes::ConnectNamedPipe;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{GUID, HRESULT, s, w};

use crate::security::current_user_sid;
use crate::win32_raii::OwnedEvent;
pub(crate) use crate::xaml_styler_io::{
    XAML_CMD_TIMEOUT_MS, XAML_DETACH_TIMEOUT_MS, XamlPipeServer, send_xaml_json,
};
use crate::xaml_styler_io::{
    cancel_overlapped, create_appcontainer_pipe, grant_appcontainer_rx, is_canceled,
    read_json_frame, to_wide, wait_overlapped,
};

/// Deskr XAML Diagnostics TAP CLSID matching `apps/xaml-styler/src/xaml_om.rs`.
const CLSID_DESKR_XAML_TAP: GUID = GUID::from_u128(0xd5e4c91a_7b2f_4f4e_9a1d_8e3b5c7f2041);
const DEFAULT_CONNECT_TIMEOUT_MS: u32 = 3_000;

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
/// (`S-1-15-2-1:(RX)`) in-process via Win32 Security APIs (`< 0.5 ms`, zero `icacls.exe` spawn).
///
/// Inside Microsoft Store MSIX packages, the immutable package install directory already grants
/// `ALL APPLICATION PACKAGES (RX)`, so `src_dll` is used directly without mutating VFS ACLs.
pub(crate) fn stage_xaml_styler_dll(src_dll: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    if crate::package_identity::is_store_packaged()
        && let Some(ref pkg_dir) = crate::package_identity::current_package_info().package_path
        && src_dll.starts_with(pkg_dir)
        && src_dll.is_file()
    {
        return Ok(src_dll.to_path_buf());
    }
    let runtime_dir = data_dir.join("runtime");
    let acl_marker = runtime_dir.join(".appcontainer_acl_v1");
    let had_dir_acl = acl_marker.is_file();
    std::fs::create_dir_all(&runtime_dir)
        .map_err(|e| format!("create {}: {e}", runtime_dir.display()))?;
    if !had_dir_acl && grant_appcontainer_rx(&runtime_dir, true).is_ok() {
        let _ = std::fs::write(&acl_marker, b"1");
    }
    let dst = runtime_dir.join("deskr_xaml_styler.dll");
    let same = files_match_fast(src_dll, &dst);
    let (final_path, copied) = if same {
        (dst, false)
    } else {
        match std::fs::copy(src_dll, &dst) {
            Ok(_) => (dst, true),
            Err(_) => {
                let ver = runtime_dir.join(format!("deskr_xaml_styler-{}.dll", std::process::id()));
                std::fs::copy(src_dll, &ver)
                    .map_err(|e| format!("copy DLL to {}: {e}", ver.display()))?;
                (ver, true)
            }
        }
    };
    if copied || !had_dir_acl {
        let _ = grant_appcontainer_rx(&final_path, false);
    }
    if copied {
        prune_stale_runtime_dlls(&runtime_dir, &final_path);
    }
    Ok(final_path)
}

fn files_match_fast(src: &Path, dst: &Path) -> bool {
    let (Ok(sm), Ok(dm)) = (std::fs::metadata(src), std::fs::metadata(dst)) else {
        return false;
    };
    if sm.len() != dm.len() {
        return false;
    }
    match (std::fs::read(src), std::fs::read(dst)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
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
    cancel: Option<&OwnedEvent>,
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

    let _ = pipe.io_event.reset();
    let mut connect_ov = OVERLAPPED { hEvent: pipe.io_event.raw(), ..Default::default() };
    // SAFETY: Arms non-blocking overlapped `ConnectNamedPipe` before calling `InitializeXamlDiagnosticsEx`.
    let connect_pending = match unsafe { ConnectNamedPipe(pipe.handle, Some(&raw mut connect_ov)) } {
        Ok(()) => false,
        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => false,
        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => true,
        Err(e) => return Err(format!("ConnectNamedPipe: {e}")),
    };

    if let Err(err) = attach_first_diag_endpoint(pid, target_kind, staged_dll, &init_json, cancel) {
        if connect_pending {
            cancel_overlapped(pipe.handle, &mut connect_ov);
        }
        return Err(err);
    }
    if connect_pending {
        wait_overlapped(
            pipe.handle, &pipe.io_event, &mut connect_ov, DEFAULT_CONNECT_TIMEOUT_MS, cancel, "ConnectNamedPipe",
        )?;
    }
    let hello = read_json_frame(&pipe, XAML_CMD_TIMEOUT_MS, cancel)?;
    if hello.get("session_token").and_then(Value::as_str) != Some(token.as_str()) {
        return Err("XAML TAP session token mismatch".to_owned());
    }
    Ok(pipe)
}

fn attach_first_diag_endpoint(
    pid: u32,
    target_kind: &str,
    staged_dll: &Path,
    init_json: &str,
    cancel: Option<&OwnedEvent>,
) -> Result<(), String> {
    let dll_str = staged_dll.to_string_lossy().into_owned();
    let mut last_hr = HRESULT(0);
    for i in 1..=16 {
        if is_canceled(cancel) {
            return Err("XAML attach canceled during shutdown".to_owned());
        }
        let ep = format!("VisualDiagConnection{i}");
        match call_init_xaml_diag(&ep, pid, &dll_str, init_json) {
            Ok(()) => return Ok(()),
            Err(hr) => last_hr = hr,
        }
    }
    Err(format!(
        "InitializeXamlDiagnosticsEx({target_kind}, pid={pid}) hr=0x{:08X}",
        last_hr.0 as u32
    ))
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

static XAML_DIAG_FN: OnceLock<Result<FnInitXamlDiagEx, i32>> = OnceLock::new();

fn resolve_init_xaml_diag_fn() -> Result<FnInitXamlDiagEx, HRESULT> {
    let cached = XAML_DIAG_FN.get_or_init(|| {
        // SAFETY: Loads documented system DLL `Windows.UI.Xaml.dll` once per process (zero refcount leak).
        let module = unsafe { LoadLibraryW(w!("Windows.UI.Xaml.dll")) }.map_err(|e| e.code().0)?;
        // SAFETY: Resolves documented `InitializeXamlDiagnosticsEx` export.
        let proc_addr = unsafe { GetProcAddress(module, s!("InitializeXamlDiagnosticsEx")) }
            .ok_or(-2147024769i32)?;
        // SAFETY: Exact `xamlOM.h` signature for `InitializeXamlDiagnosticsEx`.
        let func: FnInitXamlDiagEx = unsafe { std::mem::transmute(proc_addr) };
        Ok(func)
    });
    match cached {
        Ok(func) => Ok(*func),
        Err(hr) => Err(HRESULT(*hr)),
    }
}

/// Returns `true` when an attach error indicates a normal transient state (e.g., `ERROR_NOT_FOUND`
/// `0x80070490` while `StartMenuExperienceHost.exe` is suspended before the user opens Start).
pub(crate) fn is_transient_attach_error(err: &str) -> bool {
    err.contains("0x80070490") || err.contains("canceled during shutdown")
}

fn call_init_xaml_diag(ep: &str, pid: u32, dll_path: &str, init_data: &str) -> Result<(), HRESULT> {
    let func = resolve_init_xaml_diag_fn()?;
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

fn make_session_token(pid: u32) -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_nanos());
    let mix = nanos ^ (u128::from(pid).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    format!("{mix:032x}")
}

/// Extracts the error message when `deskr_xaml_styler.dll` returns `{"resp":"error", ...}`.
pub(crate) fn is_xaml_error_response(resp: &Value) -> Option<String> {
    if resp.get("resp").and_then(Value::as_str) == Some("error") {
        let msg = resp
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("unknown XAML styler error");
        return Some(msg.to_owned());
    }
    None
}

/// Validates a DLL `ApplyRules` reply, rejecting error replies and zero-match non-empty rulesets.
pub(crate) fn validate_apply_response(resp: &Value, expected_rules: usize) -> Result<(), String> {
    if let Some(msg) = is_xaml_error_response(resp) {
        return Err(msg);
    }
    match resp.get("resp").and_then(Value::as_str) {
        Some("apply_result") => {
            let matched = resp.get("matched_elements").and_then(Value::as_u64).unwrap_or(0);
            if expected_rules > 0 && matched == 0 {
                return Err("no XAML elements matched yet".to_owned());
            }
            Ok(())
        }
        other => Err(format!("unexpected XAML response type: {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_apply_response_rejects_errors_and_zero_matches() {
        let err_resp = serde_json::json!({
            "resp": "error",
            "message": "XAML UI dispatcher not yet captured"
        });
        assert!(validate_apply_response(&err_resp, 5).is_err());

        let zero_match = serde_json::json!({
            "resp": "apply_result",
            "preset_id": "transparent_clear",
            "matched_elements": 0,
            "applied_mutations": 0,
            "warnings": []
        });
        assert!(validate_apply_response(&zero_match, 5).is_err());
        assert!(validate_apply_response(&zero_match, 0).is_ok());

        let ok_resp = serde_json::json!({
            "resp": "apply_result",
            "preset_id": "transparent_clear",
            "matched_elements": 13,
            "applied_mutations": 13,
            "warnings": []
        });
        assert!(validate_apply_response(&ok_resp, 5).is_ok());
    }
}
