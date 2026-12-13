//! AppContainer DLL staging and current-session shell process discovery for `deskr_xaml_styler.dll`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, STILL_ACTIVE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_DOS,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcessId, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::PCWSTR;

use crate::package_identity::{
    file_exists_packaged_safe, resolve_package_sibling_file, strip_verbatim_prefix,
};
use crate::xaml_styler_io::grant_appcontainer_rx;

/// Locates `deskr_xaml_styler.dll` beside `deskr.exe` (MSIX package-safe, plus dev workspace dirs).
pub(crate) fn locate_xaml_styler_dll() -> Option<PathBuf> {
    if let Some(found) = resolve_package_sibling_file("deskr_xaml_styler.dll") {
        return Some(found);
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let clean = strip_verbatim_prefix(dir);
        candidates.push(clean.join("deskr_xaml_styler.dll"));
        if let Some(root) = clean.parent().and_then(Path::parent) {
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
    candidates
        .into_iter()
        .find(|p| file_exists_packaged_safe(p))
}

/// Copies `src_dll` into a physical runtime directory and enforces `ALL APPLICATION PACKAGES`
/// (`S-1-15-2-1:(RX)`) ACLs so both `explorer.exe` and AppContainer `StartMenuExperienceHost.exe`
/// can load it reliably across Store MSIX, per-user installs, and portable folders (`Downloads`/`Desktop`).
pub(crate) fn stage_xaml_styler_dll(src_dll: &Path, data_dir: &Path) -> Result<PathBuf, String> {
    let primary_dir = data_dir.join("runtime");
    match stage_into_runtime_dir(src_dll, &primary_dir) {
        Ok(path) => Ok(path),
        Err(primary_err) => {
            if let Some(fallback_dir) = fallback_runtime_dir(&primary_dir)
                && let Ok(path) = stage_into_runtime_dir(src_dll, &fallback_dir)
            {
                return Ok(path);
            }
            Err(primary_err)
        }
    }
}

fn fallback_runtime_dir(primary_dir: &Path) -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("deskr").join("runtime"))
        .filter(|p| p != primary_dir);
    if local.is_some() {
        return local;
    }
    let tmp = std::env::temp_dir().join("deskr-runtime");
    (tmp != primary_dir).then_some(tmp)
}

fn stage_into_runtime_dir(src_dll: &Path, runtime_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(runtime_dir)
        .map_err(|e| format!("create {}: {e}", runtime_dir.display()))?;
    let physical_dir = resolve_physical_path(runtime_dir);
    grant_appcontainer_rx(&physical_dir, true).map_err(|e| {
        format!(
            "grant ALL APPLICATION PACKAGES (S-1-15-2-1) RX ACL on '{}': {e}",
            physical_dir.display()
        )
    })?;

    let dst = runtime_dir.join("deskr_xaml_styler.dll");
    let same = files_match_fast(src_dll, &dst);
    let (staged_path, copied) = if same {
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
    let physical_dll = resolve_physical_path(&staged_path);
    grant_appcontainer_rx(&physical_dll, false).map_err(|e| {
        format!(
            "grant ALL APPLICATION PACKAGES (S-1-15-2-1) RX ACL on '{}': {e}",
            physical_dll.display()
        )
    })?;
    if copied {
        prune_stale_runtime_dlls(runtime_dir, &staged_path);
    }
    Ok(physical_dll)
}

/// Resolves the true physical NTFS path via `GetFinalPathNameByHandleW` (unwrapping MSIX VFS
/// redirection and symlinks so unpackaged `explorer.exe` can load the staged DLL).
fn resolve_physical_path(path: &Path) -> PathBuf {
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: Opens read-only metadata handle (`dwDesiredAccess = 0`) to query final NTFS path.
    let Ok(handle) = (unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }) else {
        return strip_verbatim_prefix(path);
    };
    if handle.is_invalid() || handle == INVALID_HANDLE_VALUE {
        return strip_verbatim_prefix(path);
    }
    let mut buf = vec![0u16; 512];
    // SAFETY: `handle` is an open filesystem handle; `buf` receives the NUL-terminated final path.
    let len = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, VOLUME_NAME_DOS) } as usize;
    let resolved = if len > 0 && len < buf.len() {
        strip_verbatim_prefix(Path::new(&String::from_utf16_lossy(&buf[..len])))
    } else if len >= buf.len() {
        let mut big = vec![0u16; len + 1];
        // SAFETY: Resized buffer holds the full final path length reported above.
        let len2 = unsafe { GetFinalPathNameByHandleW(handle, &mut big, VOLUME_NAME_DOS) } as usize;
        if len2 > 0 && len2 < big.len() {
            strip_verbatim_prefix(Path::new(&String::from_utf16_lossy(&big[..len2])))
        } else {
            strip_verbatim_prefix(path)
        }
    } else {
        strip_verbatim_prefix(path)
    };
    // SAFETY: Closes owned filesystem handle opened above.
    let _ = unsafe { CloseHandle(handle) };
    resolved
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
