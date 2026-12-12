//! Documented `Windows.UI.Xaml.dll!InitializeXamlDiagnosticsEx` attach and reply validation for `deskr_xaml_styler.dll`.

use std::path::Path;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use windows::Win32::Foundation::{ERROR_IO_PENDING, ERROR_PIPE_CONNECTED};
use windows::Win32::System::IO::OVERLAPPED;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Pipes::ConnectNamedPipe;
use windows::core::{GUID, HRESULT, s, w};

use crate::security::current_user_sid;
use crate::win32_raii::OwnedEvent;
pub(crate) use crate::xaml_styler_io::{
    XAML_CMD_TIMEOUT_MS, XAML_DETACH_TIMEOUT_MS, XamlPipeServer, send_xaml_json,
};
use crate::xaml_styler_io::{
    cancel_overlapped, create_appcontainer_pipe, is_canceled, read_json_frame, to_wide,
    wait_overlapped,
};

/// Deskr XAML Diagnostics TAP CLSID matching `apps/xaml-styler/src/xaml_om.rs`.
const CLSID_DESKR_XAML_TAP: GUID = GUID::from_u128(0xd5e4c91a_7b2f_4f4e_9a1d_8e3b5c7f2041);
const DEFAULT_CONNECT_TIMEOUT_MS: u32 = 3_000;

/// Attaches `staged_dll` to `pid` via documented `InitializeXamlDiagnosticsEx` and returns the authenticated pipe.
pub(crate) fn attach_xaml_session(
    pid: u32,
    target_kind: &str,
    staged_dll: &Path,
    cancel: Option<&OwnedEvent>,
) -> Result<XamlPipeServer, String> {
    let sid = current_user_sid().map_err(|e| e.to_string())?;
    let token = make_session_token(pid);
    let pipe_name = format!(
        r"\\.\pipe\deskr-xaml-{sid}-{target_kind}-{pid}-{}-v1",
        &token[..8]
    );
    let pipe = create_appcontainer_pipe(&pipe_name, &sid)?;
    let init_json = serde_json::json!({
        "pipe_name": pipe_name,
        "session_token": token,
        "target_kind": target_kind,
    })
    .to_string();

    let _ = pipe.io_event.reset();
    let mut connect_ov = OVERLAPPED {
        hEvent: pipe.io_event.raw(),
        ..Default::default()
    };
    // SAFETY: Arms non-blocking overlapped `ConnectNamedPipe` before calling `InitializeXamlDiagnosticsEx`.
    let connect_pending = match unsafe { ConnectNamedPipe(pipe.handle, Some(&raw mut connect_ov)) }
    {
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
            pipe.handle,
            &pipe.io_event,
            &mut connect_ov,
            DEFAULT_CONNECT_TIMEOUT_MS,
            cancel,
            "ConnectNamedPipe",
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

type Pc = *const u16;
// SAFETY: Function pointer ABI matching `xamlOM.h` `InitializeXamlDiagnosticsEx`.
type FnInitXamlDiagEx = unsafe extern "system" fn(Pc, u32, Pc, Pc, GUID, Pc) -> HRESULT;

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
        func(
            ep_w.as_ptr(),
            pid,
            empty_w.as_ptr(),
            dll_w.as_ptr(),
            CLSID_DESKR_XAML_TAP,
            data_w.as_ptr(),
        )
    };
    if hr.is_ok() { Ok(()) } else { Err(hr) }
}

fn make_session_token(pid: u32) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos());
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
            let matched = resp
                .get("matched_elements")
                .and_then(Value::as_u64)
                .unwrap_or(0);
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
