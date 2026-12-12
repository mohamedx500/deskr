//! AppContainer DLL staging and current-session shell process discovery for `deskr_xaml_styler.dll`.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::xaml_styler_io::grant_appcontainer_rx;

/// Locates `deskr_xaml_styler.dll` beside `deskr.exe` (or dev workspace build dirs).
pub(crate) fn locate_xaml_styler_dll() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("deskr_xaml_styler.dll"));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            candidates.push(
                root.join("apps")
                    .join("xaml-styler")
                    .join("target")
                    .join("release")
                    .join("deskr_xaml_styler.dll"),
            );
            candidates.push(
                root.join("apps")
                    .join("xaml-styler")
                    .join("target")
                    .join("debug")
                    .join("deskr_xaml_styler.dll"),
            );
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
    let Ok(rd) = std::fs::read_dir(runtime_dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p == keep {
            continue;
        }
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
            let nul = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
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
    let alive =
        // SAFETY: Queries process exit code from valid process handle.
        unsafe { GetExitCodeProcess(h, &raw mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32;
    // SAFETY: Closes opened process handle.
    let _ = unsafe { CloseHandle(h) };
    alive
}
