//! Win32 popup `HMENU` construction and modal tracking helpers for [`crate::context_menu`].

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, HMENU, MENU_ITEM_FLAGS, MF_CHECKED, MF_DISABLED, MF_GRAYED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SetForegroundWindow, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TrackPopupMenuEx, WM_NULL,
};
use windows_core::PCWSTR;

use crate::context_menu::DeskrMenuEntry;

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn append_deskr_submenu(hmenu: HMENU, label: &str, entries: &[DeskrMenuEntry]) {
    if entries.is_empty() {
        return;
    }
    // SAFETY: Appends separator to existing popup `hmenu`.
    let _ = unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null()) };
    let rest = if entries.len() >= 2 && !entries[0].is_separator && entries[1].is_separator {
        populate_menu(hmenu, &entries[..1]);
        &entries[2..]
    } else {
        entries
    };
    // SAFETY: Allocates child submenu owned by parent `hmenu`.
    let Ok(sub) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    populate_menu(sub, rest);
    let label_w = to_wide(label);
    // SAFETY: Attaches `sub` under `hmenu` (parent `DestroyMenu` owns and frees `sub`).
    let _ = unsafe {
        AppendMenuW(
            hmenu,
            MF_POPUP | MF_STRING,
            sub.0 as usize,
            PCWSTR(label_w.as_ptr()),
        )
    };
}

pub(crate) fn populate_menu(hmenu: HMENU, entries: &[DeskrMenuEntry]) {
    for entry in entries {
        if entry.is_separator {
            // SAFETY: Appends menu separator.
            let _ = unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null()) };
            continue;
        }
        let label_w = to_wide(&entry.label);
        if !entry.submenu.is_empty() {
            // SAFETY: Allocates child submenu owned by parent `hmenu`.
            if let Ok(sub) = unsafe { CreatePopupMenu() } {
                populate_menu(sub, &entry.submenu);
                let flags = MF_POPUP | MF_STRING;
                let _ =
                    // SAFETY: Attaches submenu `sub` to `hmenu`.
                    unsafe { AppendMenuW(hmenu, flags, sub.0 as usize, PCWSTR(label_w.as_ptr())) };
            }
            continue;
        }
        let flags = MF_STRING
            | if entry.checked {
                MF_CHECKED
            } else {
                MENU_ITEM_FLAGS(0)
            }
            | if !entry.enabled {
                MF_GRAYED | MF_DISABLED
            } else {
                MENU_ITEM_FLAGS(0)
            };
        let id = usize::from(entry.id);
        // SAFETY: Appends menu command with valid `label_w`.
        let _ = unsafe { AppendMenuW(hmenu, flags, id, PCWSTR(label_w.as_ptr())) };
    }
}

pub(crate) fn track_menu_cmd(hwnd: HWND, hmenu: HMENU, screen_x: i32, screen_y: i32) -> u32 {
    // SAFETY: Releases any active mouse capture before entering modal `TrackPopupMenuEx`.
    let _ = unsafe { ReleaseCapture() };
    // SAFETY: MSDN requires `SetForegroundWindow` before `TrackPopupMenuEx`.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    // SAFETY: Displays modal popup menu and returns chosen command ID (`0` if cancelled).
    let res = unsafe {
        TrackPopupMenuEx(
            hmenu,
            (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            screen_x,
            screen_y,
            hwnd,
            None,
        )
    };
    // SAFETY: MSDN `PostMessageW(WM_NULL)` ensures clean popup dismissal.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    res.0 as u32
}
