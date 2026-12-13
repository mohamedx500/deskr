//! Runtime HKCU metadata reader, host-liveness check, and desktop-folder predicate.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{CloseHandle, HMODULE, MAX_PATH, STILL_ACTIVE};
use windows::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, REG_VALUE_TYPE, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_PublicDesktop, IShellItemArray, KF_FLAG_DEFAULT,
    SHGetKnownFolderPath, SIGDN_FILESYSPATH,
};
use windows::core::{PCWSTR, PWSTR};

/// Registry path written by `deskr.exe --host` while active.
pub const DEFAULT_STATE_SUBKEY: &str = r"Software\deskr\ShellMenu";

static DLL_MODULE: AtomicUsize = AtomicUsize::new(0);

/// Records the DLL's `HMODULE` during `DllMain(DLL_PROCESS_ATTACH)`.
pub fn set_module_handle(hinst: usize) {
    DLL_MODULE.store(hinst, Ordering::Relaxed);
}

/// Snapshot of runtime labels and executable paths shared by `deskr.exe --host`.
#[derive(Debug, Clone)]
pub struct RuntimeMenuState {
    pub active: bool,
    pub host_pid: u32,
    pub exe_path: PathBuf,
    pub icon_spec: String,
    pub title_root: String,
    pub title_create_box: String,
    pub title_toggle_boxes: String,
    pub title_settings: String,
    pub title_restore_defaults: String,
}

impl RuntimeMenuState {
    /// Reads live runtime state from `HKCU\<subkey>`, falling back cleanly to defaults.
    pub fn load_from(subkey: &str) -> Self {
        let dll_dir = current_dll_dir();
        let default_exe = dll_dir
            .as_ref()
            .map(|d| d.join("deskr.exe"))
            .unwrap_or_else(|| PathBuf::from("deskr.exe"));
        let default_icon = dll_dir
            .as_ref()
            .map(|d| {
                let ico = d.join("assets").join("shell_menu").join("deskr.ico");
                if ico.is_file() {
                    format!("{},0", ico.display())
                } else {
                    format!("{},0", d.join("deskr-center.exe").display())
                }
            })
            .unwrap_or_else(|| format!("{},0", default_exe.display()));

        let mut hkey = HKEY::default();
        let sub_w = to_wide(subkey);
        // SAFETY: Opens `HKCU\<subkey>` read-only if present.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_w.as_ptr()),
                Some(0),
                KEY_QUERY_VALUE,
                &raw mut hkey,
            )
        };
        if rc.is_err() {
            return Self::inactive(default_exe, default_icon);
        }

        let active = read_dword(hkey, "Active").unwrap_or(0) == 1;
        let host_pid = read_dword(hkey, "HostPid").unwrap_or(0);
        let exe_path = read_string(hkey, "ExePath")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or(default_exe);
        let icon_spec = read_string(hkey, "IconPath")
            .filter(|s| !s.is_empty())
            .unwrap_or(default_icon);
        let state = Self {
            active,
            host_pid,
            exe_path,
            icon_spec,
            title_root: read_string(hkey, "TitleRoot").unwrap_or_else(|| "Deskr".to_owned()),
            title_create_box: read_string(hkey, "TitleCreateBox")
                .unwrap_or_else(|| "Create a Box".to_owned()),
            title_toggle_boxes: read_string(hkey, "TitleToggleBoxes")
                .unwrap_or_else(|| "Hide Boxes".to_owned()),
            title_settings: read_string(hkey, "TitleSettings")
                .unwrap_or_else(|| "Settings".to_owned()),
            title_restore_defaults: read_string(hkey, "TitleRestoreDefaults")
                .unwrap_or_else(|| "Restore Windows defaults".to_owned()),
        };
        // SAFETY: Closes opened registry key unconditionally.
        let _ = unsafe { RegCloseKey(hkey) };
        state
    }

    fn inactive(exe_path: PathBuf, icon_spec: String) -> Self {
        Self {
            active: false,
            host_pid: 0,
            exe_path,
            icon_spec,
            title_root: "Deskr".to_owned(),
            title_create_box: "Create a Box".to_owned(),
            title_toggle_boxes: "Hide Boxes".to_owned(),
            title_settings: "Settings".to_owned(),
            title_restore_defaults: "Restore Windows defaults".to_owned(),
        }
    }

    /// Returns `true` only when `Active == 1` AND the recorded `--host` PID is still alive.
    pub fn is_host_alive(&self) -> bool {
        self.active && is_pid_alive(self.host_pid)
    }
}

/// Returns `true` when `pid` refers to a currently running Windows process.
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: Queries minimal process status handle without elevated privileges.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let mut exit_code = 0u32;
    // SAFETY: Reads exit status of valid `handle`.
    let alive = unsafe { GetExitCodeProcess(handle, &raw mut exit_code) }.is_ok()
        && exit_code == STILL_ACTIVE.0 as u32;
    // SAFETY: Closes opened process handle unconditionally.
    let _ = unsafe { CloseHandle(handle) };
    alive
}

/// Returns `true` when `psi_items` targets the Desktop background (never clutters normal folders).
pub fn is_desktop_background_target(psi_items: Option<&IShellItemArray>) -> bool {
    let Some(arr) = psi_items else {
        return true;
    };
    // SAFETY: Queries item count on valid `IShellItemArray`.
    let count = unsafe { arr.GetCount() }.unwrap_or(0);
    if count == 0 {
        return true;
    }
    // SAFETY: Retrieves background folder item `0` from `IShellItemArray`.
    let Ok(item) = (unsafe { arr.GetItemAt(0) }) else {
        return true;
    };
    // SAFETY: Queries filesystem path for the background folder; virtual desktop returns Err.
    let Ok(raw_pwstr) = (unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }) else {
        return true;
    };
    let path_str = pwstr_to_string_and_free(raw_pwstr);
    matches_known_desktop_path(&path_str)
}

/// Checks whether `candidate` matches the user Desktop or Public Desktop path.
pub fn matches_known_desktop_path(candidate: &str) -> bool {
    let norm = normalize_dir(candidate);
    if norm.is_empty() {
        return true;
    }
    for folder_id in [&FOLDERID_Desktop, &FOLDERID_PublicDesktop] {
        // SAFETY: Queries known Windows folder path; result freed immediately below.
        if let Ok(raw) = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) } {
            let known = normalize_dir(&pwstr_to_string_and_free(raw));
            if !known.is_empty() && norm == known {
                return true;
            }
        }
    }
    false
}

/// Allocates a `CoTaskMemAlloc` NUL-terminated UTF-16 `PWSTR` required by `IExplorerCommand`.
pub fn alloc_co_task_pwstr(text: &str) -> windows::core::Result<PWSTR> {
    let wide = to_wide(text);
    let byte_len = wide.len().saturating_mul(std::mem::size_of::<u16>());
    // SAFETY: Allocates COM task memory freed by the Shell caller via `CoTaskMemFree`.
    let ptr = unsafe { CoTaskMemAlloc(byte_len) }.cast::<u16>();
    if ptr.is_null() {
        return Err(windows::core::Error::from(
            windows::Win32::Foundation::E_OUTOFMEMORY,
        ));
    }
    // SAFETY: `ptr` has capacity for `wide.len()` `u16` elements.
    unsafe { std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len()) };
    Ok(PWSTR(ptr))
}

/// Launches `exe` detached with `args` and `CREATE_NO_WINDOW`.
pub fn launch_deskr_command(exe: &Path, args: &[&str]) -> windows::core::Result<()> {
    let _ = Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn();
    Ok(())
}

fn current_dll_dir() -> Option<PathBuf> {
    let raw = DLL_MODULE.load(Ordering::Relaxed);
    let hmod = if raw == 0 {
        None
    } else {
        Some(HMODULE(raw as *mut c_void))
    };
    let mut buf = vec![0u16; MAX_PATH as usize * 2];
    // SAFETY: Queries full filesystem path of this DLL into writable `buf`.
    let len = unsafe { GetModuleFileNameW(hmod, &mut buf) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    path.parent().map(Path::to_path_buf)
}

fn normalize_dir(path: &str) -> String {
    path.trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

fn pwstr_to_string_and_free(pwstr: PWSTR) -> String {
    if pwstr.is_null() {
        return String::new();
    }
    // SAFETY: `pwstr` is a NUL-terminated UTF-16 string allocated by COM.
    let s = unsafe { pwstr.to_string() }.unwrap_or_default();
    // SAFETY: Releases COM-allocated `pwstr` once.
    unsafe { CoTaskMemFree(Some(pwstr.0.cast::<c_void>())) };
    s
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let name_w = to_wide(name);
    let mut val = 0u32;
    let mut len = 4u32;
    let mut ty = REG_VALUE_TYPE::default();
    // SAFETY: Queries 4-byte `REG_DWORD` value into stack `val`.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            Some((&raw mut val).cast::<u8>()),
            Some(&raw mut len),
        )
    };
    (rc.is_ok() && ty == REG_DWORD).then_some(val)
}

fn read_string(hkey: HKEY, name: &str) -> Option<String> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: Queries byte length of string value `name_w`.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            None,
            Some(&raw mut len),
        )
    };
    if rc.is_err() || len < 2 {
        return None;
    }
    let mut buf = vec![0u8; len as usize];
    // SAFETY: Reads `len` bytes into `buf`.
    let rc2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            Some(buf.as_mut_ptr()),
            Some(&raw mut len),
        )
    };
    if rc2.is_err() {
        return None;
    }
    let u16s: Vec<u16> = buf[..len as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&w| w != 0)
        .collect();
    Some(String::from_utf16_lossy(&u16s))
}
