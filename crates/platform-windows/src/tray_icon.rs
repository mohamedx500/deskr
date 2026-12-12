//! Resident Windows system tray icon (`Shell_NotifyIconW`) with `TaskbarCreated` recovery.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use deskr_platform::{HostInputEvent, PlatformError, TrayCommand, TrayHost, TrayMenuLabels};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, FindWindowW, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, HICON,
    LR_DEFAULTCOLOR, MF_STRING, PostMessageW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_LBUTTONDBLCLK,
    WM_NCDESTROY, WM_NULL, WM_RBUTTONUP, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static TRAY_CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);
/// Official multi-resolution Deskr app icon (`16..=256 px` PNG-compressed RGBA frames).
const DESKR_APP_ICO: &[u8] = include_bytes!("../../../assets/shell_menu/deskr.ico");
/// Clean capitalized hover tooltip shown in Windows System Tray / Hidden Icons.
const TRAY_TOOLTIP: &str = "Deskr";
const WM_TRAY_CALLBACK: u32 = WM_APP + 42;
const TRAY_ICON_UID: u32 = 1;
const CMD_OPEN_CENTER: u16 = 1;
const CMD_TOGGLE_BOXES: u16 = 2;
const CMD_RESTORE_DEFAULTS: u16 = 3;
const CMD_EXIT: u16 = 4;

struct TrayState {
    taskbar_created_msg: u32,
    tx: mpsc::Sender<HostInputEvent>,
    wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    boxes_visible: Cell<bool>,
    labels: RefCell<TrayMenuLabels>,
    icon: Cell<HICON>,
    registered: Cell<bool>,
}

/// Manages the `--host` notification area icon and localized popup menu.
pub struct WindowsTrayIcon {
    handle: OwnedHwnd,
    state: Rc<TrayState>,
}

impl WindowsTrayIcon {
    /// Creates and registers the `deskr` tray icon with `Shell_NotifyIconW`.
    pub fn create(
        tx: mpsc::Sender<HostInputEvent>,
        wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
        labels: TrayMenuLabels,
    ) -> Result<Self, PlatformError> {
        let class_name = format!(
            "DeskrTrayIcon_{}_{}",
            std::process::id(),
            TRAY_CLASS_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let class = RegisteredClass::register(&class_name, tray_wndproc)?;
        // SAFETY: `"TaskbarCreated"` is a static NUL-terminated UTF-16 string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let hwnd = create_hidden_tray_hwnd(class.hinstance(), class.class_pcwstr())?;
        let icon = build_deskr_tray_hicon()?;
        let state = Rc::new(TrayState {
            taskbar_created_msg,
            tx,
            wakeup,
            boxes_visible: Cell::new(true),
            labels: RefCell::new(labels),
            icon: Cell::new(icon),
            registered: Cell::new(false),
        });
        let handle = OwnedHwnd::attach_state(hwnd, class, &state);
        let tray = Self { handle, state };
        let _ = register_tray_icon(tray.handle.hwnd(), &tray.state);
        Ok(tray)
    }
}

impl TrayHost for WindowsTrayIcon {
    fn set_boxes_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
        self.state.boxes_visible.set(visible);
        Ok(())
    }

    fn set_labels(&mut self, labels: TrayMenuLabels) -> Result<(), PlatformError> {
        *self.state.labels.borrow_mut() = labels;
        if self.state.registered.get() {
            let nid = build_nid(self.handle.hwnd(), self.state.icon.get());
            // SAFETY: Updates tooltip on registered tray icon.
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const nid) };
        }
        Ok(())
    }

    fn re_register(&mut self) -> Result<(), PlatformError> {
        refresh_tray_icon_for_dpi(&self.state);
        register_tray_icon(self.handle.hwnd(), &self.state)
    }
}

impl Drop for WindowsTrayIcon {
    fn drop(&mut self) {
        if self.state.registered.replace(false) {
            let nid = build_nid(self.handle.hwnd(), HICON::default());
            // SAFETY: Deletes tray icon cleanly on `--host` shutdown.
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const nid) };
        }
        let icon = self.state.icon.replace(HICON::default());
        if !icon.is_invalid() {
            // SAFETY: Destroys `HICON` created by `CreateIconFromResourceEx`.
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}

fn refresh_tray_icon_for_dpi(state: &TrayState) {
    if let Ok(fresh) = build_deskr_tray_hicon() {
        let old = state.icon.replace(fresh);
        if !old.is_invalid() {
            // SAFETY: Destroys previous `HICON` once replaced.
            let _ = unsafe { DestroyIcon(old) };
        }
    }
}

fn register_tray_icon(hwnd: HWND, state: &TrayState) -> Result<(), PlatformError> {
    let mut nid = build_nid(hwnd, state.icon.get());
    // SAFETY: Registers notification icon with `Shell_NotifyIconW(NIM_ADD)`.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &raw const nid) }.as_bool() {
        nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: Requests modern `NOTIFYICON_VERSION_4` callbacks.
        let _ = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &raw const nid) };
        state.registered.set(true);
    }
    Ok(())
}

fn build_nid(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_UID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    for (dst, src) in nid.szTip.iter_mut().zip(TRAY_TOOLTIP.encode_utf16()) {
        *dst = src;
    }
    nid
}

fn create_hidden_tray_hwnd(hinstance: HINSTANCE, cls: PCWSTR) -> Result<HWND, PlatformError> {
    // SAFETY: Unowned hidden window receiving `WM_TRAY_CALLBACK` and `TaskbarCreated`.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls,
            w!("deskr_tray_host"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
    };
    match hwnd {
        Ok(h) if !h.0.is_null() => Ok(h),
        Ok(_) | Err(_) => Err(PlatformError::OperationFailed(
            "CreateWindowExW(TrayHost) failed".into(),
        )),
    }
}

/// Queries the HiDPI small-icon pixel dimensions (`SM_CXSMICON`/`SM_CYSMICON`) for the taskbar monitor.
fn taskbar_tray_icon_size_px() -> (i32, i32) {
    // SAFETY: Queries taskbar window DPI (falling back to system DPI) for crisp tray scaling.
    let dpi = unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).ok();
        let raw = taskbar.map_or(0, |h| GetDpiForWindow(h));
        if raw >= 96 {
            raw
        } else {
            GetDpiForSystem().max(96)
        }
    };
    // SAFETY: Returns exact DPI-scaled small tray icon dimensions (16/20/24/32 px).
    let (cx, cy) = unsafe {
        (
            GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 64),
            GetSystemMetricsForDpi(SM_CYSMICON, dpi).clamp(16, 64),
        )
    };
    (cx, cy)
}

/// Selects the sharpest icon frame from a multi-resolution `.ico` container for `target_px`.
fn select_ico_frame(ico: &[u8], target_px: u32) -> Option<(u32, &[u8])> {
    if ico.len() < 6
        || u16::from_le_bytes([ico[0], ico[1]]) != 0
        || u16::from_le_bytes([ico[2], ico[3]]) != 1
    {
        return None;
    }
    let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
    let mut best_ge: Option<(u32, &[u8])> = None;
    let mut best_max: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        if base + 16 > ico.len() {
            break;
        }
        let w = match ico[base] {
            0 => 256u32,
            n => u32::from(n),
        };
        let sz = u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]])
            as usize;
        let off = u32::from_le_bytes([
            ico[base + 12],
            ico[base + 13],
            ico[base + 14],
            ico[base + 15],
        ]) as usize;
        let Some(frame) = ico.get(off..off.saturating_add(sz)) else {
            continue;
        };
        if w >= target_px && best_ge.is_none_or(|(bw, _)| w < bw) {
            best_ge = Some((w, frame));
        }
        if best_max.is_none_or(|(bw, _)| w > bw) {
            best_max = Some((w, frame));
        }
    }
    best_ge.or(best_max)
}

/// Decodes the official multi-resolution Deskr `.ico` at the taskbar's HiDPI small-icon size.
fn build_deskr_tray_hicon() -> Result<HICON, PlatformError> {
    let (cx, cy) = taskbar_tray_icon_size_px();
    build_deskr_tray_hicon_for_size(cx, cy)
}

fn build_deskr_tray_hicon_for_size(cx: i32, cy: i32) -> Result<HICON, PlatformError> {
    let target = cx.max(cy).max(16) as u32;
    let (_, frame) = select_ico_frame(DESKR_APP_ICO, target).ok_or_else(|| {
        PlatformError::OperationFailed("embedded Deskr ICO has no valid frame".into())
    })?;
    // SAFETY: `frame` is a valid PNG/DIB icon image slice decoded by Win32 at `(cx, cy)` with full alpha.
    unsafe { CreateIconFromResourceEx(frame, true, 0x0003_0000, cx, cy, LR_DEFAULTCOLOR) }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateIconFromResourceEx(tray): {e}")))
}

// SAFETY: Standard Win32 window procedure for `WindowsTrayIcon`.
unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCDESTROY {
        // SAFETY: Clears `GWLP_USERDATA` and drops `Rc<TrayState>` once.
        let ptr = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) } as *const TrayState;
        if !ptr.is_null() {
            // SAFETY: `ptr` originated from `Rc::into_raw`.
            drop(unsafe { Rc::from_raw(ptr) });
        }
        // SAFETY: Forward `WM_NCDESTROY` to `DefWindowProcW`.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `GWLP_USERDATA` holds `TrayState` on this UI thread.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const TrayState;
    // SAFETY: Shared `&TrayState` on UI thread.
    if let Some(state) = unsafe { ptr.as_ref() } {
        if msg == state.taskbar_created_msg && state.taskbar_created_msg != 0 {
            refresh_tray_icon_for_dpi(state);
            let _ = register_tray_icon(hwnd, state);
            return LRESULT(0);
        }
        if msg == WM_CLOSE {
            emit_tray_cmd(state, TrayCommand::ExitCleanly);
            return LRESULT(0);
        }
        if msg == WM_TRAY_CALLBACK {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_popup(hwnd, state),
                NIN_SELECT | WM_LBUTTONDBLCLK => {
                    emit_tray_cmd(state, TrayCommand::OpenControlCenter)
                }
                _ => {}
            }
            return LRESULT(0);
        }
    }
    // SAFETY: Default message processing.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn show_tray_popup(hwnd: HWND, state: &TrayState) {
    // SAFETY: Creates temporary popup menu destroyed before returning.
    let Ok(hmenu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let labels = state.labels.borrow().clone();
    let toggle_label = if state.boxes_visible.get() {
        &labels.hide_boxes
    } else {
        &labels.show_boxes
    };
    append_menu_str(hmenu, CMD_OPEN_CENTER, &labels.open_center);
    append_menu_str(hmenu, CMD_TOGGLE_BOXES, toggle_label);
    append_menu_str(hmenu, CMD_RESTORE_DEFAULTS, &labels.restore_defaults);
    append_menu_str(hmenu, CMD_EXIT, &labels.exit_cleanly);

    let mut pt = POINT::default();
    // SAFETY: Queries cursor screen coordinates for menu anchor.
    let _ = unsafe { GetCursorPos(&raw mut pt) };
    // SAFETY: MSDN requires `SetForegroundWindow` before `TrackPopupMenuEx` so dismissal works.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    // SAFETY: Displays modal menu and returns chosen command ID.
    let cmd = unsafe {
        TrackPopupMenuEx(
            hmenu,
            (TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            pt.x,
            pt.y,
            hwnd,
            None,
        )
    };
    // SAFETY: MSDN `PostMessage(WM_NULL)` ensures menu loop exits cleanly.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    // SAFETY: Destroys temporary `HMENU`.
    let _ = unsafe { DestroyMenu(hmenu) };
    match cmd.0 as u16 {
        CMD_OPEN_CENTER => emit_tray_cmd(state, TrayCommand::OpenControlCenter),
        CMD_TOGGLE_BOXES => emit_tray_cmd(state, TrayCommand::ToggleBoxesVisible),
        CMD_RESTORE_DEFAULTS => emit_tray_cmd(state, TrayCommand::RestoreDefaults),
        CMD_EXIT => emit_tray_cmd(state, TrayCommand::ExitCleanly),
        _ => {}
    }
}

fn append_menu_str(hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU, id: u16, text: &str) {
    let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `hmenu` is a live menu handle and `w` is NUL-terminated UTF-16.
    let _ = unsafe { AppendMenuW(hmenu, MF_STRING, usize::from(id), PCWSTR(w.as_ptr())) };
}

fn emit_tray_cmd(state: &TrayState, cmd: TrayCommand) {
    if state.tx.send(HostInputEvent::TrayCommand(cmd)).is_ok()
        && let Some(wake) = &state.wakeup
    {
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_deskr_ico_selects_crisp_hidpi_frames_and_decodes_hicons() {
        for (req, expect_w) in [(16, 16), (20, 24), (24, 24), (32, 32)] {
            let (w, frame) = select_ico_frame(DESKR_APP_ICO, req).expect("ico frame");
            assert_eq!(w, expect_w);
            assert!(frame.starts_with(b"\x89PNG"));
            let hicon = build_deskr_tray_hicon_for_size(req as i32, req as i32).expect("hicon");
            assert!(!hicon.is_invalid());
            // SAFETY: Destroys test-created `HICON`.
            let _ = unsafe { DestroyIcon(hicon) };
        }
    }

    #[test]
    fn tray_tooltip_uses_capitalized_deskr_brand() {
        let nid = build_nid(HWND::default(), HICON::default());
        let end = nid
            .szTip
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(nid.szTip.len());
        assert_eq!(String::from_utf16_lossy(&nid.szTip[..end]), "Deskr");
    }
}
