//! Live Windows taskbar item enumeration, input language, clock/date, and fullscreen detection.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use deskr_core::RectI32;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetAncestor, GA_ROOTOWNER, GetForegroundWindow, GetWindowLongW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow, ShowWindow,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use crate::reg_hkcu::to_wide;

/// Single pinned or live-running application displayed on Deskr's Taskbar surface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskbarRuntimeItem {
    /// Clean human-readable display title.
    pub title: String,
    /// Optional `.lnk` or `.exe` path used for icon extraction and launching.
    pub icon_or_launch_path: Option<PathBuf>,
    /// Live top-level window handle (`0` when pinned-only and not running).
    pub hwnd: isize,
    /// True when the application currently has a running window.
    pub is_running: bool,
    /// True when this window is the foreground active window.
    pub is_active: bool,
}

/// Live taskbar tray telemetry (clock, date, active keyboard language).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveTaskbarStatus {
    /// Formatted local time (`HH:MM`).
    pub time_text: String,
    /// Formatted local date (`M/D/YYYY`).
    pub date_text: String,
    /// Short active keyboard layout indicator (`ENG`, `AR`, etc.).
    pub input_lang: String,
}

/// Reads current Windows local time, date, and foreground keyboard layout code (`ENG`/`AR`/etc.).
#[must_use]
pub fn read_live_taskbar_status() -> LiveTaskbarStatus {
    // SAFETY: `GetLocalTime` returns the current local system time with no pointer preconditions.
    let st = unsafe { GetLocalTime() };
    let hour12 = match st.wHour % 12 {
        0 => 12,
        h => h,
    };
    let ampm = if st.wHour >= 12 { "PM" } else { "AM" };
    let time_text = format!("{hour12}:{:02} {ampm}", st.wMinute);
    let date_text = format!("{}/{}/{}", st.wMonth, st.wDay, st.wYear);

    // SAFETY: Queries foreground window and its thread ID to read active keyboard layout.
    let fg = unsafe { GetForegroundWindow() };
    let mut pid = 0u32;
    let tid = if fg.0.is_null() {
        0
    } else {
        // SAFETY: Reads owning thread ID of live foreground HWND `fg`.
        unsafe { GetWindowThreadProcessId(fg, Some(&raw mut pid)) }
    };
    // SAFETY: Queries keyboard layout handle for `tid` (or current thread if 0).
    let hkl = unsafe { GetKeyboardLayout(tid) };
    let primary_lang = (hkl.0 as usize) & 0x03FF;
    let input_lang = primary_lang_to_code(primary_lang).to_owned();
    LiveTaskbarStatus {
        time_text,
        date_text,
        input_lang,
    }
}

fn primary_lang_to_code(primary_lang_id: usize) -> &'static str {
    match primary_lang_id {
        0x01 => "AR",
        0x04 => "ZHO",
        0x07 => "DEU",
        0x09 => "ENG",
        0x0A => "ESP",
        0x0C => "FRA",
        0x10 => "ITA",
        0x11 => "JPN",
        0x12 => "KOR",
        0x16 => "POR",
        0x19 => "RUS",
        0x1F => "TUR",
        _ => "ENG",
    }
}

/// Enumerates pinned Windows taskbar shortcuts merged with live running top-level app windows.
#[must_use]
pub fn enumerate_taskbar_items() -> Vec<TaskbarRuntimeItem> {
    let mut out = scan_pinned_taskbar_links();
    let live = scan_running_app_windows();
    let mut matched_paths: HashSet<String> = HashSet::new();

    for win in live {
        let key = win
            .icon_or_launch_path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().to_ascii_lowercase());
        if let Some(ref k) = key
            && let Some(pinned) = out.iter_mut().find(|p| {
                !p.is_running
                    && p.title.to_ascii_lowercase().contains(k.as_str())
            })
        {
            pinned.hwnd = win.hwnd;
            pinned.is_running = true;
            pinned.is_active = win.is_active;
            matched_paths.insert(k.clone());
            continue;
        }
        out.push(win);
    }
    out
}

fn scan_pinned_taskbar_links() -> Vec<TaskbarRuntimeItem> {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let dir = PathBuf::from(appdata)
        .join("Microsoft")
        .join("Internet Explorer")
        .join("Quick Launch")
        .join("User Pinned")
        .join("TaskBar");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let title = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !title.is_empty() {
                items.push(TaskbarRuntimeItem {
                    title,
                    icon_or_launch_path: Some(p),
                    hwnd: 0,
                    is_running: false,
                    is_active: false,
                });
            }
        }
    }
    items.sort_by_key(|a| a.title.to_ascii_lowercase());
    items
}

struct EnumCtx {
    fg: HWND,
    self_pid: u32,
    items: Vec<TaskbarRuntimeItem>,
}

fn scan_running_app_windows() -> Vec<TaskbarRuntimeItem> {
    // SAFETY: Queries current foreground window handle.
    let fg = unsafe { GetForegroundWindow() };
    let mut ctx = EnumCtx {
        fg,
        self_pid: std::process::id(),
        items: Vec::new(),
    };
    let ptr = (&raw mut ctx) as isize;
    // SAFETY: Enumerates top-level desktop windows synchronously; `ctx` stays live on stack.
    let _ = unsafe { EnumWindows(Some(enum_taskbar_window_proc), LPARAM(ptr)) };
    ctx.items
}

// SAFETY: `EnumWindows` callback populating caller's stack-owned `EnumCtx`.
unsafe extern "system" fn enum_taskbar_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx_ptr = lparam.0 as *mut EnumCtx;
    if ctx_ptr.is_null() {
        return BOOL(0);
    }
    // SAFETY: `ctx_ptr` points to the live `EnumCtx` inside `scan_running_app_windows`.
    let ctx = unsafe { &mut *ctx_ptr };
    if !is_taskbar_eligible_window(hwnd, ctx.self_pid) {
        return BOOL(1);
    }
    let title = read_window_title(hwnd);
    if title.is_empty() {
        return BOOL(1);
    }
    let exe = query_window_exe_path(hwnd);
    ctx.items.push(TaskbarRuntimeItem {
        title,
        icon_or_launch_path: exe,
        hwnd: hwnd.0 as isize,
        is_running: true,
        is_active: hwnd == ctx.fg,
    });
    BOOL(1)
}

fn is_taskbar_eligible_window(hwnd: HWND, self_pid: u32) -> bool {
    // SAFETY: Read-only window visibility, style, PID, and cloaked queries on `hwnd`.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(hwnd, Some(&raw mut pid));
        if pid == self_pid || pid == 0 {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 && (ex & WS_EX_APPWINDOW.0) == 0 {
            return false;
        }
        let root_owner = GetAncestor(hwnd, GA_ROOTOWNER);
        if !root_owner.0.is_null() && root_owner != hwnd && (ex & WS_EX_APPWINDOW.0) == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let rc = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        rc.is_err() || cloaked == 0
    }
}

fn read_window_title(hwnd: HWND) -> String {
    // SAFETY: Queries title length and copies UTF-16 text into `buf`.
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        let got = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

fn query_window_exe_path(hwnd: HWND) -> Option<PathBuf> {
    let mut pid = 0u32;
    // SAFETY: Queries owning process ID for `hwnd`.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: Opens process with minimal `PROCESS_QUERY_LIMITED_INFORMATION` read access.
    let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 520];
    let mut len = buf.len() as u32;
    // SAFETY: Reads full executable path into stack buffer `buf` and closes `proc`.
    let ok = unsafe {
        QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &raw mut len)
            .is_ok()
    };
    // SAFETY: Closes owned process handle once.
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(proc) };
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

/// Focuses, restores, or minimizes a live taskbar window — or launches a pinned shortcut.
pub fn activate_or_toggle_taskbar_item(item: &TaskbarRuntimeItem) {
    if item.hwnd != 0 {
        let hwnd = HWND(item.hwnd as *mut core::ffi::c_void);
        // SAFETY: Standard Win32 window activation/restore/minimize on user-clicked app HWND.
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            } else if item.is_active {
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
            } else {
                let _ = SetForegroundWindow(hwnd);
            }
        }
        return;
    }
    if let Some(ref path) = item.icon_or_launch_path {
        shell_open_path(path);
    }
}

/// Opens a file, shortcut, or `ms-settings:` URI via documented `ShellExecuteW("open")`.
pub fn shell_open_path(path: &Path) {
    let w_path = to_wide(&path.to_string_lossy());
    // SAFETY: Documented `ShellExecuteW` launching user-selected shortcut or URI.
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(w_path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Opens Windows Quick Settings / Sound & Network panel cleanly without shell injection.
pub fn open_windows_quick_settings() {
    shell_open_path(Path::new("ms-settings:sound"));
}

/// Opens Windows Date/Time & Notifications settings cleanly.
pub fn open_windows_notifications() {
    shell_open_path(Path::new("ms-settings:notifications"));
}

/// Returns `true` when the foreground window covers the full monitor rectangle (fullscreen game/video).
#[must_use]
pub fn is_foreground_fullscreen_on_rect(monitor_px: RectI32) -> bool {
    // SAFETY: Queries foreground window handle, owning PID, and screen rectangle read-only.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        let _ = GetWindowThreadProcessId(fg, Some(&raw mut pid));
        if pid == std::process::id() {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &raw mut r).is_err() {
            return false;
        }
        let covers = r.left <= monitor_px.x + 2
            && r.top <= monitor_px.y + 2
            && r.right >= monitor_px.x + monitor_px.width - 2
            && r.bottom >= monitor_px.y + monitor_px.height - 2;
        covers && !is_shell_desktop_window(fg)
    }
}

fn is_shell_desktop_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: Reads UTF-16 class name into stack buffer.
    let len = unsafe { windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut buf) } as usize;
    let cls = String::from_utf16_lossy(&buf[..len]);
    matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}
