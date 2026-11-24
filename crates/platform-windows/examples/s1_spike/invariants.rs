//! Live invariant capture, COM `ToggleDesktop` (`Win+D`), and safe Explorer restart helpers.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use deskr_platform::{DesktopIconState, PlatformError};
use deskr_platform_windows::desktop_hierarchy::detect_desktop_hierarchy;
use deskr_platform_windows::icon_visibility::read_desktop_icon_state;
use windows::Win32::Foundation::{CloseHandle, MAX_PATH};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{IShellDispatch4, Shell};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::{PCWSTR, PWSTR, w};

/// Captured pre/post invariants ensuring zero lost user files or unintended permanent settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantTuple {
    pub icon_state: DesktopIconState,
    pub desktop_manifest_hash: u64,
    pub desktop_entry_count: usize,
    pub cursors_hash: u64,
}

pub fn capture_invariants() -> Result<InvariantTuple, PlatformError> {
    let icon_state = read_desktop_icon_state()?;
    let (desktop_manifest_hash, desktop_entry_count) = hash_desktop_manifests()?;
    let cursors_hash = hash_cursors_registry()?;
    Ok(InvariantTuple {
        icon_state,
        desktop_manifest_hash,
        desktop_entry_count,
        cursors_hash,
    })
}

pub fn verify_invariants_restored(
    before: &InvariantTuple,
    after: &InvariantTuple,
    scenario: &str,
) -> Result<(), PlatformError> {
    if before.desktop_manifest_hash != after.desktop_manifest_hash
        || before.desktop_entry_count != after.desktop_entry_count
    {
        return Err(PlatformError::OperationFailed(format!(
            "{scenario}: desktop file manifest changed ({} entries / {:#x} -> {} entries / {:#x})",
            before.desktop_entry_count,
            before.desktop_manifest_hash,
            after.desktop_entry_count,
            after.desktop_manifest_hash
        )));
    }
    if before.cursors_hash != after.cursors_hash {
        return Err(PlatformError::OperationFailed(format!(
            "{scenario}: HKCU\\Control Panel\\Cursors hash changed"
        )));
    }
    if before.icon_state != after.icon_state {
        return Err(PlatformError::OperationFailed(format!(
            "{scenario}: desktop icon state mismatch: before={:?}, after={:?}",
            before.icon_state, after.icon_state
        )));
    }
    Ok(())
}

/// Invokes `IShellDispatch4::ToggleDesktop` (the documented COM equivalent of `Win+D`).
pub fn com_toggle_desktop() -> Result<(), PlatformError> {
    // SAFETY: Initializes COM STA on the current thread; balanced by `CoUninitialize` below.
    let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let should_uninit = hr.is_ok();
    let res = (|| -> Result<(), PlatformError> {
        // SAFETY: `Shell` is the documented shell automation coclass implementing `IShellDispatch4`.
        let dispatch: IShellDispatch4 = unsafe { CoCreateInstance(&Shell, None, CLSCTX_ALL) }
            .map_err(|e| PlatformError::OperationFailed(format!("CoCreateInstance(Shell): {e}")))?;
        // SAFETY: `ToggleDesktop` takes no arguments and toggles the desktop show/restore state.
        unsafe { dispatch.ToggleDesktop() }
            .map_err(|e| PlatformError::OperationFailed(format!("ToggleDesktop failed: {e}")))
    })();
    if should_uninit {
        // SAFETY: Matches successful `CoInitializeEx` on this thread.
        unsafe { CoUninitialize() };
    }
    res
}

/// RAII guard ensuring `explorer.exe` is running when Scenario 3 finishes or unwinds.
pub struct ExplorerSafetyGuard;

impl Drop for ExplorerSafetyGuard {
    fn drop(&mut self) {
        if find_tray_and_progman().is_err() {
            let _ = launch_explorer();
            let _ = wait_for_explorer_ready(Duration::from_secs(8));
        }
    }
}

/// Terminates the current `explorer.exe` shell process and waits for the restarted shell.
pub fn restart_explorer_and_wait() -> Result<(u32, u32, Duration), PlatformError> {
    let old_pid = find_shell_pid()?;
    let start = Instant::now();
    // SAFETY: `OpenProcess` with `PROCESS_TERMINATE` targets the current user's `explorer.exe`.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, old_pid) }
        .map_err(|e| PlatformError::OperationFailed(format!("OpenProcess(explorer): {e}")))?;
    // SAFETY: `handle` is an open handle to `explorer.exe`.
    let term_res = unsafe { TerminateProcess(handle, 1) };
    // SAFETY: `WaitForSingleObject` awaits process exit cleanly before closing.
    let _ = unsafe { WaitForSingleObject(handle, 3_000) };
    // SAFETY: Close owned process handle.
    let _ = unsafe { CloseHandle(handle) };
    term_res
        .map_err(|e| PlatformError::OperationFailed(format!("TerminateProcess(explorer): {e}")))?;

    // Give Windows shell auto-restart up to 1.5s; launch explicitly via schtasks if still absent.
    if wait_for_explorer_ready(Duration::from_millis(1500)).is_err() {
        launch_explorer()?;
        wait_for_explorer_ready(Duration::from_secs(8))?;
    }
    let new_pid = find_shell_pid()?;
    Ok((old_pid, new_pid, start.elapsed()))
}

fn find_shell_pid() -> Result<u32, PlatformError> {
    // SAFETY: Static UTF-16 class name lookup.
    let tray_hwnd = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }
        .map_err(|e| PlatformError::OperationFailed(format!("Shell_TrayWnd absent: {e}")))?;
    let mut pid = 0u32;
    // SAFETY: `tray_hwnd` is a live `Shell_TrayWnd` and `pid` receives its owning process ID.
    let _ = unsafe { GetWindowThreadProcessId(tray_hwnd, Some(&raw mut pid)) };
    if pid == 0 {
        return Err(PlatformError::OperationFailed(
            "Shell_TrayWnd returned pid=0".into(),
        ));
    }
    Ok(pid)
}

fn find_tray_and_progman() -> Result<(windows::Win32::Foundation::HWND, isize), PlatformError> {
    // SAFETY: Static UTF-16 class name lookup.
    let tray = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }
        .map_err(|e| PlatformError::OperationFailed(format!("Shell_TrayWnd absent: {e}")))?;
    let info = detect_desktop_hierarchy()?;
    let Some(defview) = info.defview_hwnd else {
        return Err(PlatformError::OperationFailed(
            "SHELLDLL_DefView not ready yet".into(),
        ));
    };
    let progman = windows::Win32::Foundation::HWND(info.progman_hwnd as *mut std::ffi::c_void);
    let dv = windows::Win32::Foundation::HWND(defview as *mut std::ffi::c_void);
    // SAFETY: `IsWindowVisible` checks whether Explorer has completed initial shell window show.
    let ready = unsafe {
        IsWindowVisible(tray).as_bool()
            && IsWindowVisible(progman).as_bool()
            && IsWindowVisible(dv).as_bool()
    };
    if !ready {
        return Err(PlatformError::OperationFailed(
            "Explorer shell windows created but not yet shown".into(),
        ));
    }
    Ok((tray, info.progman_hwnd))
}

fn wait_for_explorer_ready(timeout: Duration) -> Result<(), PlatformError> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        deskr_platform_windows::desktop_window::pump_pending_messages();
        if find_tray_and_progman().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(PlatformError::OperationFailed(
        "timed out waiting for restarted explorer.exe shell".into(),
    ))
}

fn launch_explorer() -> Result<(), PlatformError> {
    let win_dir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let explorer = PathBuf::from(win_dir).join("explorer.exe");
    let explorer_str = explorer.to_string_lossy().to_string();
    let task_name = format!("deskr_spike_explorer_{}", std::process::id());
    let worker = std::thread::spawn(move || run_schtasks_explorer(&task_name, &explorer_str));
    while !worker.is_finished() {
        deskr_platform_windows::desktop_window::pump_pending_messages();
        std::thread::sleep(Duration::from_millis(15));
    }
    if worker.join().ok().is_some_and(|ok| ok) {
        return Ok(());
    }
    let _ = deskr_platform_windows::desktop_attach::spawn_on_default_desktop(&explorer, &[])?;
    Ok(())
}

fn run_schtasks_explorer(task_name: &str, explorer_str: &str) -> bool {
    let create = std::process::Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            task_name,
            "/TR",
            explorer_str,
            "/SC",
            "ONCE",
            "/ST",
            "00:00",
            "/IT",
            "/F",
        ])
        .output();
    if let Ok(out) = create
        && out.status.success()
    {
        let _ = std::process::Command::new("schtasks")
            .args(["/Run", "/TN", task_name])
            .output();
        std::thread::sleep(Duration::from_millis(400));
        let _ = std::process::Command::new("schtasks")
            .args(["/Delete", "/TN", task_name, "/F"])
            .output();
        return true;
    }
    false
}

fn hash_desktop_manifests() -> Result<(u64, usize), PlatformError> {
    let mut entries = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        collect_dir_entries(
            &PathBuf::from(profile).join("Desktop"),
            "user",
            &mut entries,
        )?;
    }
    if let Ok(public) = std::env::var("PUBLIC") {
        collect_dir_entries(
            &PathBuf::from(public).join("Desktop"),
            "public",
            &mut entries,
        )?;
    }
    entries.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for item in &entries {
        hash = fnv1a_update(hash, item.as_bytes());
    }
    Ok((hash, entries.len()))
}

fn collect_dir_entries(dir: &Path, tag: &str, out: &mut Vec<String>) -> Result<(), PlatformError> {
    if !dir.is_dir() {
        return Ok(());
    }
    let read = fs::read_dir(dir)
        .map_err(|e| PlatformError::OperationFailed(format!("read_dir {}: {e}", dir.display())))?;
    for item in read {
        let entry = item.map_err(|e| PlatformError::OperationFailed(format!("dir entry: {e}")))?;
        let meta = entry
            .metadata()
            .map_err(|e| PlatformError::OperationFailed(format!("metadata: {e}")))?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        out.push(format!(
            "{tag}:{}:{}:{}:{}",
            entry.file_name().to_string_lossy(),
            meta.is_dir(),
            meta.len(),
            mtime
        ));
    }
    Ok(())
}

fn hash_cursors_registry() -> Result<u64, PlatformError> {
    let mut key = HKEY::default();
    // SAFETY: Read-only open of `HKCU\Control Panel\Cursors` for invariant verification.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Control Panel\Cursors"),
            Some(0),
            KEY_READ,
            &raw mut key,
        )
    };
    if status.0 != 0 {
        return Ok(0);
    }

    let mut pairs = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = vec![0u16; MAX_PATH as usize];
        let mut name_len = u32::try_from(name_buf.len()).unwrap_or(260);
        let mut val_type = 0u32;
        let mut data = vec![0u8; 1024];
        let mut data_len = u32::try_from(data.len()).unwrap_or(1024);
        // SAFETY: Buffers are valid writable slices of `name_len` and `data_len`.
        let res = unsafe {
            RegEnumValueW(
                key,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &raw mut name_len,
                None,
                Some(&raw mut val_type),
                Some(data.as_mut_ptr()),
                Some(&raw mut data_len),
            )
        };
        if res.0 != 0 {
            break;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let payload = &data[..data_len as usize];
        pairs.push((name, val_type, payload.to_vec()));
        idx += 1;
    }
    // SAFETY: Close read-only registry handle.
    let _ = unsafe { RegCloseKey(key) };

    pairs.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for (name, ty, bytes) in pairs {
        hash = fnv1a_update(hash, name.as_bytes());
        hash = fnv1a_update(hash, &ty.to_le_bytes());
        hash = fnv1a_update(hash, &bytes);
    }
    Ok(hash)
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
