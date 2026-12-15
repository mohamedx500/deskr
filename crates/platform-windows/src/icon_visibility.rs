//! Non-destructive native desktop icon visibility inspection, control, and RAII guard.

use std::time::{Duration, Instant};

use deskr_platform::{DesktopIconState, PlatformError};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::Shell::{SHELLSTATEA, SHGetSetSettings, SSF_HIDEICONS};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindowVisible, SW_HIDE, SW_SHOW,
    ShowWindowAsync, WS_VISIBLE,
};
use windows::core::w;

use crate::desktop_hierarchy::detect_desktop_hierarchy;

/// Synchronously waits for the next DWM composition frame so freshly committed DirectComposition
/// surfaces or repainted Explorer redirection bitmaps are latched before lifting a handoff cover.
pub fn flush_dwm_frame() {
    // SAFETY: `DwmFlush` blocks safely until the next Desktop Window Manager composition vsync.
    let _ = unsafe { DwmFlush() };
}

/// Forces a synchronous repaint of visible `SysListView32` and `SHELLDLL_DefView` surfaces so
/// DWM updates its live redirection bitmap before an opaque handoff cover dismisses.
pub fn force_repaint_native_desktop() {
    let Ok(h) = detect_desktop_hierarchy() else {
        return;
    };
    let flags = RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN;
    if let Some(raw) = h.listview_hwnd {
        let hwnd = HWND(raw as *mut std::ffi::c_void);
        if is_hwnd_visible(hwnd) {
            // SAFETY: `hwnd` is a live visible `SysListView32` handle.
            let _ = unsafe { RedrawWindow(Some(hwnd), None, None, flags) };
        }
    }
    if let Some(raw) = h.defview_hwnd {
        let hwnd = HWND(raw as *mut std::ffi::c_void);
        if is_hwnd_visible(hwnd) {
            // SAFETY: `hwnd` is a live visible `SHELLDLL_DefView` handle.
            let _ = unsafe { RedrawWindow(Some(hwnd), None, None, flags) };
        }
    }
}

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

/// Selects exact `SHELLDLL_DefView` and `SysListView32` visibility targets.
///
/// On Windows 11 24H2/26H2 Raised Desktop (`Progman` with `WS_EX_NOREDIRECTIONBITMAP`), whenever no
/// child `WorkerW` has been spawned yet (e.g., fresh boot or Explorer restart), `SHELLDLL_DefView`
/// composites the desktop wallpaper itself; hiding `SHELLDLL_DefView` blanks the entire wallpaper
/// to `#000000` (even behind the taskbar). Hiding ONLY `SysListView32` hides native icons while
/// preserving the live Windows wallpaper across all shell topologies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NativeIconVisibilityPlan {
    pub(crate) defview_visible: bool,
    pub(crate) listview_visible: Option<bool>,
}

#[must_use]
pub(crate) const fn plan_native_icon_visibility(
    has_listview: bool,
    visible: bool,
) -> NativeIconVisibilityPlan {
    if visible {
        NativeIconVisibilityPlan {
            defview_visible: true,
            listview_visible: if has_listview { Some(true) } else { None },
        }
    } else if has_listview {
        NativeIconVisibilityPlan {
            defview_visible: true,
            listview_visible: Some(false),
        }
    } else {
        NativeIconVisibilityPlan {
            defview_visible: false,
            listview_visible: None,
        }
    }
}

/// Fast zero-registry probe returning `true` if Explorer's native desktop icon list is visible.
#[must_use]
pub fn is_native_desktop_visible_fast() -> bool {
    let Ok(h) = detect_desktop_hierarchy() else {
        return false;
    };
    if let Some(lv) = h.listview_hwnd {
        is_hwnd_visible(HWND(lv as *mut std::ffi::c_void))
    } else {
        h.defview_hwnd
            .is_some_and(|raw| is_hwnd_visible(HWND(raw as *mut std::ffi::c_void)))
    }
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

/// Sets native desktop icon visibility via ephemeral `ShowWindowAsync` on `SysListView32` while
/// keeping `SHELLDLL_DefView` visible so Windows 11 24H2/26H2 wallpaper rendering stays intact.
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
    let listview = hierarchy
        .listview_hwnd
        .map(|raw| HWND(raw as *mut std::ffi::c_void));
    let plan = plan_native_icon_visibility(listview.is_some(), visible);
    let t0 = Instant::now();
    let timeout = Duration::from_millis(2000);

    if let (Some(lv), Some(lv_want)) = (listview, plan.listview_visible) {
        if !lv_want {
            show_window_checked(lv, SW_HIDE, "SysListView32")?;
            // Wait for `SysListView32` to drop `WS_VISIBLE` BEFORE healing a hidden `SHELLDLL_DefView`
            // so native desktop icons never flash for even a single frame.
            wait_until(
                || !has_ws_visible_style(lv),
                timeout,
                "timed out waiting for SysListView32 WS_VISIBLE=false",
            )?;
            if plan.defview_visible && !is_hwnd_visible(defview) {
                show_window_checked(defview, SW_SHOW, "SHELLDLL_DefView")?;
            }
        } else {
            show_window_checked(defview, SW_SHOW, "SHELLDLL_DefView")?;
            show_window_checked(lv, SW_SHOW, "SysListView32")?;
        }
    } else {
        let cmd = if plan.defview_visible {
            SW_SHOW
        } else {
            SW_HIDE
        };
        show_window_checked(defview, cmd, "SHELLDLL_DefView")?;
    }

    wait_until_plan_settled(defview, listview, plan, timeout)?;
    if visible {
        // Wait one DWM vsync so `SysListView32` composites behind any covering
        // `UnboxedDesktopOverlay` before the overlay dismisses (zero blank frame, zero flash).
        // SAFETY: `DwmFlush` synchronously waits for the next DWM composition frame.
        let _ = unsafe { DwmFlush() };
    }
    tracing::debug!(
        visible,
        elapsed_ms = t0.elapsed().as_millis(),
        "set_desktop_icons_visible settled"
    );
    Ok(())
}

fn show_window_checked(
    hwnd: HWND,
    cmd: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD,
    label: &str,
) -> Result<(), PlatformError> {
    // SAFETY: `hwnd` is a live desktop shell handle; `ShowWindowAsync` never blocks cross-process.
    if unsafe { ShowWindowAsync(hwnd, cmd) }.as_bool() {
        Ok(())
    } else {
        Err(PlatformError::OperationFailed(format!(
            "ShowWindowAsync({label}) returned false"
        )))
    }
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

fn wait_until_plan_settled(
    defview: HWND,
    listview: Option<HWND>,
    plan: NativeIconVisibilityPlan,
    timeout: Duration,
) -> Result<(), PlatformError> {
    wait_until(
        || {
            is_hwnd_visible(defview) == plan.defview_visible
                && listview
                    .zip(plan.listview_visible)
                    .is_none_or(|(lv, want)| {
                        is_hwnd_visible(lv) == want && has_ws_visible_style(lv) == want
                    })
        },
        timeout,
        "timed out waiting for SHELLDLL_DefView/SysListView32 visibility state",
    )
}

fn wait_until(
    mut predicate: impl FnMut() -> bool,
    timeout: Duration,
    err_msg: &str,
) -> Result<(), PlatformError> {
    let start = Instant::now();
    while !predicate() {
        if start.elapsed() >= timeout {
            return Err(PlatformError::OperationFailed(err_msg.into()));
        }
        crate::desktop_window::pump_pending_messages();
        let _ = crate::desktop_window_state::wait_idle_pumping_messages(Duration::from_millis(10));
    }
    Ok(())
}

fn has_ws_visible_style(hwnd: HWND) -> bool {
    // SAFETY: `GetWindowLongPtrW(GWL_STYLE)` reads style flags without mutating `hwnd`.
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
    (style & WS_VISIBLE.0) != 0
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
        if self.original.defview_visible || self.original.listview_visible {
            let _ = set_desktop_icons_visible(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_native_icon_visibility_keeps_defview_visible_to_preserve_win11_wallpaper() {
        assert_eq!(
            plan_native_icon_visibility(true, false),
            NativeIconVisibilityPlan {
                defview_visible: true,
                listview_visible: Some(false),
            },
            "hiding icons must keep SHELLDLL_DefView visible so Win11 24H2/26H2 wallpaper never turns black"
        );
        assert_eq!(
            plan_native_icon_visibility(true, true),
            NativeIconVisibilityPlan {
                defview_visible: true,
                listview_visible: Some(true),
            }
        );
        assert_eq!(
            plan_native_icon_visibility(false, false),
            NativeIconVisibilityPlan {
                defview_visible: false,
                listview_visible: None,
            }
        );
    }
}
