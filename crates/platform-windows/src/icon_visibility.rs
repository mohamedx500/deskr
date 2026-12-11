//! Non-destructive native desktop icon visibility inspection, control, and RAII guard.

use std::time::{Duration, Instant};

use deskr_platform::{DesktopIconState, PlatformError};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::Shell::{SHELLSTATEA, SHGetSetSettings, SSF_HIDEICONS};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, IsWindowVisible, SW_HIDE, SW_SHOW, ShowWindowAsync,
};
use windows::core::w;

use crate::desktop_hierarchy::detect_desktop_hierarchy;

/// Returns the PID of the `explorer.exe` process currently owning `SHELLDLL_DefView`.
#[must_use]
pub fn current_explorer_pid() -> Option<u32> {
    let hierarchy = detect_desktop_hierarchy().ok()?;
    let defview_raw = hierarchy.defview_hwnd?;
    let defview = HWND(defview_raw as *mut std::ffi::c_void);
    let mut pid = 0u32;
    // SAFETY: `defview` is a queried desktop HWND; `GetWindowThreadProcessId` writes the owner PID.
    let _ = unsafe { GetWindowThreadProcessId(defview, Some(&raw mut pid)) };
    (pid != 0).then_some(pid)
}

/// Fast zero-registry probe returning `true` if Explorer's `SHELLDLL_DefView` or `SysListView32` is visible.
#[must_use]
pub fn is_native_desktop_visible_fast() -> bool {
    let Ok(h) = detect_desktop_hierarchy() else {
        return false;
    };
    h.defview_hwnd
        .is_some_and(|raw| is_hwnd_visible(HWND(raw as *mut std::ffi::c_void)))
        || h.listview_hwnd
            .is_some_and(|raw| is_hwnd_visible(HWND(raw as *mut std::ffi::c_void)))
}

/// Reads current `HideIcons` registry value, `SHGetSetSettings`, and window visibility.
pub fn read_desktop_icon_state() -> Result<DesktopIconState, PlatformError> {
    let hierarchy = detect_desktop_hierarchy()?;
    let defview_visible = hierarchy
        .defview_hwnd
        .is_some_and(|raw| is_hwnd_visible(HWND(raw as *mut std::ffi::c_void)));
    let listview_visible = hierarchy
        .listview_hwnd
        .is_some_and(|raw| is_hwnd_visible(HWND(raw as *mut std::ffi::c_void)));

    Ok(DesktopIconState {
        registry_hide_icons: read_registry_hide_icons()?,
        shell_hide_icons: read_shell_f_hide_icons(),
        defview_visible,
        listview_visible,
    })
}

/// Sets native desktop icon visibility via ephemeral `ShowWindowAsync` on `SHELLDLL_DefView`.
///
/// When `visible` is `true`, both `SHELLDLL_DefView` and `SysListView32` receive `SW_SHOW`.
pub fn set_desktop_icons_visible(visible: bool) -> Result<(), PlatformError> {
    let hierarchy = detect_desktop_hierarchy()?;
    let defview_raw = hierarchy.defview_hwnd.ok_or_else(|| {
        PlatformError::OperationFailed(
            "cannot toggle desktop icons: missing SHELLDLL_DefView".into(),
        )
    })?;
    let defview = HWND(defview_raw as *mut std::ffi::c_void);
    let cmd = if visible { SW_SHOW } else { SW_HIDE };

    // SAFETY: `defview` is a live `SHELLDLL_DefView` window handle; `ShowWindowAsync` never blocks.
    let ok = unsafe { ShowWindowAsync(defview, cmd) }.as_bool();
    if !ok {
        return Err(PlatformError::OperationFailed(
            "ShowWindowAsync(SHELLDLL_DefView) returned false".into(),
        ));
    }

    let listview = hierarchy
        .listview_hwnd
        .map(|raw| HWND(raw as *mut std::ffi::c_void));
    if visible && let Some(lv) = listview {
        // SAFETY: `listview` is a live `SysListView32` handle restored alongside `SHELLDLL_DefView`.
        let _ = unsafe { ShowWindowAsync(lv, SW_SHOW) };
    }

    wait_until_visible_equals(defview, listview, visible, Duration::from_millis(2000))
}

/// Retries restoring native desktop icons while Explorer finishes restarting or settling.
pub fn restore_icons_with_explorer_settle() -> Result<(), PlatformError> {
    let deadline = Instant::now() + Duration::from_millis(2000);
    loop {
        match read_desktop_icon_state() {
            Ok(current) if current.defview_visible && current.listview_visible => return Ok(()),
            Ok(_) => match set_desktop_icons_visible(true) {
                Ok(()) => return Ok(()),
                Err(err) if Instant::now() < deadline => {
                    tracing::debug!(error = %err, "retrying icon restore while Explorer settles");
                }
                Err(err) => return Err(err),
            },
            Err(err) if Instant::now() < deadline => {
                tracing::debug!(error = %err, "waiting for Explorer shell hierarchy to settle");
            }
            Err(err) => return Err(err),
        }
        let _ = crate::desktop_window_state::wait_idle_pumping_messages(Duration::from_millis(50));
    }
}

fn wait_until_visible_equals(
    defview: HWND,
    listview: Option<HWND>,
    expected: bool,
    timeout: Duration,
) -> Result<(), PlatformError> {
    let is_ready = || {
        is_hwnd_visible(defview) == expected
            && listview.is_none_or(|lv| is_hwnd_visible(lv) == expected)
    };
    let start = Instant::now();
    while !is_ready() {
        if start.elapsed() >= timeout {
            return Err(PlatformError::OperationFailed(format!(
                "timed out waiting for SHELLDLL_DefView/SysListView32 visible={expected}"
            )));
        }
        crate::desktop_window::pump_pending_messages();
        let _ = crate::desktop_window_state::wait_idle_pumping_messages(Duration::from_millis(10));
    }
    Ok(())
}

fn is_hwnd_visible(hwnd: HWND) -> bool {
    // SAFETY: `IsWindowVisible` safely checks window style visibility for any `HWND`.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

fn read_shell_f_hide_icons() -> bool {
    let mut state = SHELLSTATEA::default();
    // SAFETY: `state` is properly initialized and `SSF_HIDEICONS` reads only `fHideIcons` (bit 12).
    unsafe { SHGetSetSettings(Some(&raw mut state), SSF_HIDEICONS, false) };
    (state._bitfield1 & (1 << 12)) != 0
}

fn read_registry_hide_icons() -> Result<Option<u32>, PlatformError> {
    let mut key = HKEY::default();
    let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    let key_ptr = &raw mut key;
    // SAFETY: `subkey` is a static UTF-16 string and `key_ptr` receives the opened handle.
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, key_ptr) };
    if status.0 != 0 {
        return Err(PlatformError::OperationFailed(format!(
            "RegOpenKeyExW(Explorer\\Advanced) failed with code {}",
            status.0
        )));
    }

    let mut value = 0u32;
    let mut value_type = REG_VALUE_TYPE::default();
    let mut len = u32::try_from(std::mem::size_of::<u32>())
        .map_err(|e| PlatformError::OperationFailed(format!("size_of overflow: {e}")))?;
    // SAFETY: `key` is an open registry key and `value` points to 4 writable bytes.
    let q_status = unsafe {
        RegQueryValueExW(
            key,
            w!("HideIcons"),
            None,
            Some(&raw mut value_type),
            Some((&raw mut value).cast()),
            Some(&raw mut len),
        )
    };
    // SAFETY: `key` was opened above and is closed unconditionally here.
    let _ = unsafe { RegCloseKey(key) };

    if q_status.0 == 2 {
        return Ok(None);
    }
    if q_status.0 != 0 || value_type != REG_DWORD {
        return Err(PlatformError::OperationFailed(format!(
            "RegQueryValueExW(HideIcons) failed with code {}",
            q_status.0
        )));
    }
    Ok(Some(value))
}

/// RAII guard guaranteeing `SHELLDLL_DefView` & `SysListView32` are restored on drop/panic.
pub struct DesktopStateGuard {
    original: DesktopIconState,
}

impl DesktopStateGuard {
    /// Captures the current desktop icon visibility before any live S1/R3 probe mutates state.
    pub fn capture() -> Result<Self, PlatformError> {
        let original = read_desktop_icon_state()?;
        Ok(Self { original })
    }

    /// Returns the original pre-probe icon state snapshot.
    #[must_use]
    pub const fn original(&self) -> &DesktopIconState {
        &self.original
    }
}

impl Drop for DesktopStateGuard {
    fn drop(&mut self) {
        if self.original.defview_visible {
            let _ = set_desktop_icons_visible(true);
        }
    }
}
