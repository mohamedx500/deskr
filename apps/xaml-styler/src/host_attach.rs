//! Host-side helpers for AppContainer-safe DLL staging, SID-ACL Named Pipe creation,
//! process discovery (`explorer.exe` / `StartMenuExperienceHost.exe`), and `InitializeXamlDiagnosticsEx`.

use std::path::{Path, PathBuf};
use std::process::Command;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
    PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken};
use windows::core::{PCWSTR, PWSTR};

use crate::protocol::{
    TapHello, TapInitPayload, XamlCommand, XamlResponse, read_frame, write_frame,
};
use crate::xaml_om::{CLSID_DESKR_XAML_TAP, call_initialize_xaml_diagnostics_ex, to_wide};

/// RAII Win32 Named Pipe server handle.
pub struct PipeServerHandle(pub HANDLE);

impl Drop for PipeServerHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE {
            // SAFETY: Closes owned Named Pipe server handle once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Returns the current logged-in user's Windows SID string (e.g. `S-1-5-21-...`).
pub fn current_user_sid() -> Result<String, String> {
    let mut token = HANDLE::default();
    // SAFETY: Queries current process token for `TOKEN_QUERY`.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }
        .map_err(|e| format!("OpenProcessToken: {e}"))?;

    let mut needed = 0u32;
    // SAFETY: First call queries required buffer size for `TokenUser`.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &raw mut needed) };
    let mut buf = vec![0u8; needed as usize];
    // SAFETY: Buffer has exact required length.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            needed,
            &raw mut needed,
        )
    };
    // SAFETY: Closes token handle.
    let _ = unsafe { CloseHandle(token) };
    ok.map_err(|e| format!("GetTokenInformation: {e}"))?;

    // SAFETY: Buffer holds a valid `TOKEN_USER` struct.
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    let mut sid_pwstr = PWSTR::null();
    // SAFETY: Converts valid PSID into a LocalAlloc UTF-16 string.
    unsafe { ConvertSidToStringSidW(user.User.Sid, &raw mut sid_pwstr) }
        .map_err(|e| format!("ConvertSidToStringSidW: {e}"))?;
    // SAFETY: Valid NUL-terminated UTF-16 string returned by Win32.
    let sid_str = unsafe { sid_pwstr.to_string() }.map_err(|e| format!("SID utf16: {e}"))?;
    // SAFETY: Releases `LocalAlloc` string returned by `ConvertSidToStringSidW`.
    unsafe {
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(sid_pwstr.0.cast())));
    }
    Ok(sid_str)
}

/// Builds the per-user Named Pipe path `\\.\pipe\deskr-xaml-<sid>-v1` (with optional suffix).
pub fn xaml_pipe_name(sid: &str, suffix: &str) -> String {
    if suffix.is_empty() {
        format!(r"\\.\pipe\deskr-xaml-{sid}-v1")
    } else {
        format!(r"\\.\pipe\deskr-xaml-{sid}-{suffix}-v1")
    }
}

/// Creates a per-user SID-ACL Named Pipe server that ALSO permits AppContainer shell hosts
/// (`StartMenuExperienceHost.exe` = `AC` / `S-1-15-2-1`) to connect while rejecting remote clients.
pub fn create_xaml_pipe_server(pipe_name: &str, sid: &str) -> Result<PipeServerHandle, String> {
    // Allow SYSTEM, Builtin Admins, current user SID, and local AppContainer (`AC`),
    // with Low Mandatory Label (`LW`) so AppContainer `StartMenuExperienceHost.exe` can open the pipe.
    // All commands additionally require the per-session random 128-bit `session_token` from `wszInitializationData`.
    let sddl = format!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{sid})(A;;GRGW;;;AC)S:(ML;;NW;;;LW)");
    let sddl_w = to_wide(&sddl);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Converts valid SDDL string into a LocalAlloc `SECURITY_DESCRIPTOR`.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_w.as_ptr()),
            SDDL_REVISION_1,
            &raw mut sd,
            None,
        )
    }
    .map_err(|e| format!("ConvertStringSecurityDescriptor: {e}"))?;

    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: false.into(),
    };

    let pipe_w = to_wide(pipe_name);
    // SAFETY: Creates Named Pipe with strict SID + AppContainer DACL and `PIPE_REJECT_REMOTE_CLIENTS`.
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(pipe_w.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            2_000,
            Some(&raw const sa),
        )
    };
    // SAFETY: Frees `SECURITY_DESCRIPTOR` allocated by `ConvertStringSecurityDescriptor...`.
    unsafe {
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(sd.0)));
    }
    if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
        return Err(format!(
            "CreateNamedPipeW({pipe_name}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(PipeServerHandle(handle))
}

/// Copies `src_dll` into `%LOCALAPPDATA%\deskr\runtime\deskr-xaml-styler.dll` and grants
/// `ALL APPLICATION PACKAGES` (`*S-1-15-2-1:(RX)`) so AppContainer `StartMenuExperienceHost.exe`
/// can load it cleanly even when the repo resides on OneDrive/Desktop.
pub fn stage_dll_for_appcontainer(src_dll: &Path) -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let runtime_dir = base.join("deskr").join("runtime");
    std::fs::create_dir_all(&runtime_dir)
        .map_err(|e| format!("create {}: {e}", runtime_dir.display()))?;
    let dst = runtime_dir.join("deskr-xaml-styler.dll");

    // Reuse existing staged DLL immediately if byte-identical (avoids redundant copies while loaded).
    let already_same = match (std::fs::read(src_dll), std::fs::read(&dst)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };

    let final_path = if already_same {
        dst
    } else {
        match std::fs::copy(src_dll, &dst) {
            Ok(_) => dst,
            Err(_) => {
                let ver_dst =
                    runtime_dir.join(format!("deskr-xaml-styler-{}.dll", std::process::id()));
                std::fs::copy(src_dll, &ver_dst)
                    .map_err(|e| format!("copy DLL to {}: {e}", ver_dst.display()))?;
                ver_dst
            }
        }
    };

    // Grant Read & Execute to ALL APPLICATION PACKAGES (`*S-1-15-2-1`) for AppContainer loading.
    let _ = Command::new("icacls")
        .arg(&runtime_dir)
        .args(["/grant", "*S-1-15-2-1:(OI)(CI)(RX)", "/Q"])
        .output();
    let _ = Command::new("icacls")
        .arg(&final_path)
        .args(["/grant", "*S-1-15-2-1:(RX)", "/Q"])
        .output();

    Ok(final_path)
}

/// Lists PIDs in the current Windows session matching `exe_name` (case-insensitive).
pub fn find_session_pids(exe_name: &str) -> Vec<u32> {
    let my_pid = unsafe { GetCurrentProcessId() };
    let mut my_session = 0u32;
    // SAFETY: Queries session ID of current process.
    let _ = unsafe { ProcessIdToSessionId(my_pid, &raw mut my_session) };

    // SAFETY: Creates process list snapshot via documented ToolHelp API.
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut out = Vec::new();
    // SAFETY: Iterates snapshot entries using valid `PROCESSENTRY32W`.
    if unsafe { Process32FirstW(snap, &raw mut entry) }.is_ok() {
        loop {
            let nul = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..nul]);
            if name.eq_ignore_ascii_case(exe_name) {
                let mut sess = u32::MAX;
                // SAFETY: Queries target process session ID.
                if unsafe { ProcessIdToSessionId(entry.th32ProcessID, &raw mut sess) }.is_ok()
                    && sess == my_session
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

/// Generates a per-session random hex authentication token.
pub fn generate_session_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    let pid = unsafe { GetCurrentProcessId() } as u128;
    let mixed = nanos ^ (pid.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    format!("{mixed:032x}")
}

/// Attaches `deskr-xaml-styler.dll` to `pid` via documented `InitializeXamlDiagnosticsEx`,
/// trying `VisualDiagConnection1..=VisualDiagConnection16`, and returns the connected pipe session.
pub fn attach_and_connect(
    pid: u32,
    target_kind: &str,
    staged_dll: &Path,
) -> Result<(PipeServerHandle, TapHello, String), String> {
    let sid = current_user_sid()?;
    let token = generate_session_token();
    let pipe_name = xaml_pipe_name(&sid, &format!("{target_kind}-{pid}-{}", &token[..8]));
    let pipe = create_xaml_pipe_server(&pipe_name, &sid)?;

    let init = TapInitPayload {
        pipe_name: pipe_name.clone(),
        session_token: token.clone(),
        target_kind: target_kind.to_owned(),
    };
    let init_json = serde_json::to_string(&init).map_err(|e| format!("init json: {e}"))?;
    let dll_str = staged_dll.to_string_lossy().into_owned();

    // ConnectNamedPipe in a thread so `InitializeXamlDiagnosticsEx` doesn't deadlock waiting on SetSite.
    let pipe_raw = pipe.0.0 as usize;
    let accept_thread = std::thread::spawn(move || -> Result<(), String> {
        let h = HANDLE(pipe_raw as *mut std::ffi::c_void);
        // SAFETY: Waits for TAP DLL client to connect to our open Named Pipe server.
        let res = unsafe { ConnectNamedPipe(h, None) };
        match res {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
            Err(e) => Err(format!("ConnectNamedPipe: {e}")),
        }
    });

    let mut attached_ep = None;
    let mut last_hr = None;
    for i in 1..=16 {
        let ep = format!("VisualDiagConnection{i}");
        match call_initialize_xaml_diagnostics_ex(
            &ep,
            pid,
            &dll_str,
            CLSID_DESKR_XAML_TAP,
            &init_json,
        ) {
            Ok(()) => {
                attached_ep = Some(ep);
                break;
            }
            Err(hr) => {
                last_hr = Some(hr);
            }
        }
    }

    let Some(ep) = attached_ep else {
        poke_pipe_to_unblock(&pipe_name);
        let _ = accept_thread.join();
        return Err(format!(
            "InitializeXamlDiagnosticsEx failed for pid={pid} ({target_kind}) across VisualDiagConnection1..16 (last HR=0x{:08X})",
            last_hr.map(|h| h.0 as u32).unwrap_or(0)
        ));
    };

    accept_thread
        .join()
        .map_err(|_| "accept thread panicked".to_owned())??;

    let hello: TapHello = read_frame(pipe.0)?;
    if hello.session_token != token {
        return Err("TAP handshake token mismatch".to_owned());
    }
    Ok((pipe, hello, ep))
}

fn poke_pipe_to_unblock(pipe_name: &str) {
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE, OPEN_EXISTING,
    };
    let wide = to_wide(pipe_name);
    // SAFETY: Opens our own pipe briefly to wake a blocked `ConnectNamedPipe`.
    if let Ok(h) = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    } {
        // SAFETY: Immediately closes temporary wake handle.
        let _ = unsafe { CloseHandle(h) };
    }
}

/// Sends one [`XamlCommand`] and reads the matching [`XamlResponse`].
pub fn send_command(pipe: &PipeServerHandle, cmd: &XamlCommand) -> Result<XamlResponse, String> {
    write_frame(pipe.0, cmd)?;
    read_frame(pipe.0)
}
