//! Resident Windows system tray icon (`Shell_NotifyIconW`) with `TaskbarCreated` recovery.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use deskr_core::brand::PRODUCT_NAME;
use deskr_platform::{HostInputEvent, PlatformError, TrayCommand, TrayHost, TrayMenuLabels};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, HICON, ICONINFO, MF_STRING,
    PostMessageW, RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_NCDESTROY, WM_NULL, WM_RBUTTONUP, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::win32_raii::{OwnedHwnd, RegisteredClass};

static TRAY_CLASS_COUNTER: AtomicU64 = AtomicU64::new(1);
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
    icon: HICON,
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
            icon,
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
            let nid = build_nid(self.handle.hwnd(), self.state.icon);
            // SAFETY: Updates tooltip on registered tray icon.
            let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const nid) };
        }
        Ok(())
    }

    fn re_register(&mut self) -> Result<(), PlatformError> {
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
        if !self.state.icon.is_invalid() {
            // SAFETY: Destroys programmatic `HICON` created by `CreateIconIndirect`.
            let _ = unsafe { DestroyIcon(self.state.icon) };
        }
    }
}

fn register_tray_icon(hwnd: HWND, state: &TrayState) -> Result<(), PlatformError> {
    let mut nid = build_nid(hwnd, state.icon);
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
    for (dst, src) in nid.szTip.iter_mut().zip(PRODUCT_NAME.encode_utf16()) {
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

/// Programmatic original 16x16 ARGB geometric icon (four-quadrant rounded frame) for `deskr`.
fn build_deskr_tray_hicon() -> Result<HICON, PlatformError> {
    let size = 16i32;
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Screen-compatible memory DC for creating the 16x16 DIB.
    let dc = unsafe { CreateCompatibleDC(None) };
    let mut ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let color_bmp: HBITMAP =
        // SAFETY: `bmi` is a valid 32bpp top-down DIB header.
        unsafe { CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &raw mut ptr, None, 0) }
            .map_err(|e| {
                // SAFETY: Releases temporary DC on failure.
                let _ = unsafe { DeleteDC(dc) };
                PlatformError::OperationFailed(format!("CreateDIBSection(tray): {e}"))
            })?;
    // SAFETY: `dc` is no longer needed once `CreateDIBSection` returns `color_bmp`.
    let _ = unsafe { DeleteDC(dc) };
    paint_geometric_tray_pixels(ptr.cast::<u8>(), size as usize);
    let mask_bytes = vec![0u8; (size as usize * size as usize) / 8];
    // SAFETY: 1bpp monochrome AND mask of zeroes paired with 32bpp alpha DIB.
    let mask_bmp = unsafe { CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr().cast())) };
    let info = ICONINFO {
        fIcon: true.into(),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask_bmp,
        hbmColor: color_bmp,
    };
    // SAFETY: `info` points to valid temporary GDI bitmaps destroyed immediately after.
    let icon = unsafe { CreateIconIndirect(&raw const info) }
        .map_err(|e| PlatformError::OperationFailed(format!("CreateIconIndirect: {e}")));
    // SAFETY: Destroys temporary GDI bitmaps.
    unsafe {
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
    }
    icon
}

fn paint_geometric_tray_pixels(buf: *mut u8, size: usize) {
    if buf.is_null() {
        return;
    }
    // SAFETY: `buf` points to `size * size * 4` writable BGRA bytes owned by `color_bmp`.
    let pixels = unsafe { std::slice::from_raw_parts_mut(buf, size * size * 4) };
    for y in 0..size {
        for x in 0..size {
            let border = x == 1 || x == size - 2 || y == 1 || y == size - 2;
            let inner = (3..=6).contains(&x) && (3..=6).contains(&y)
                || (9..=12).contains(&x) && (3..=6).contains(&y)
                || (3..=6).contains(&x) && (9..=12).contains(&y)
                || (9..=12).contains(&x) && (9..=12).contains(&y);
            let edge_out = x == 0 || y == 0 || x == size - 1 || y == size - 1;
            let bgra = if edge_out {
                [0, 0, 0, 0]
            } else if border || inner {
                [0xEC, 0xA8, 0x20, 0xFF]
            } else {
                [0x28, 0x20, 0x18, 0xE0]
            };
            let idx = (y * size + x) * 4;
            pixels[idx..idx + 4].copy_from_slice(&bgra);
        }
    }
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
