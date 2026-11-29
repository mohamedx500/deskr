//! `WM_DROPFILES` helper for Control Center window (`CenterWindow`, `M2.2`).

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};

struct DropGuard(HDROP);
impl Drop for DropGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from `WM_DROPFILES` `wParam` and is released once via `DragFinish`.
        unsafe { DragFinish(self.0) };
    }
}

pub(crate) fn enable_file_drop(hwnd: HWND) {
    // SAFETY: Standard Win32 shell file-drop registration on our owned `CenterWindow`.
    unsafe { DragAcceptFiles(hwnd, true) };
}

pub(crate) fn extract_dropped_paths(wparam: WPARAM) -> Vec<PathBuf> {
    let hdrop = HDROP(wparam.0 as *mut _);
    let _guard = DropGuard(hdrop);
    // SAFETY: `0xFFFF_FFFF` queries dropped file count from valid `HDROP`.
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) }.min(512);
    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: `None` queries character length excluding NUL for item `idx`.
        let len = unsafe { DragQueryFileW(hdrop, idx, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        // SAFETY: `buf` holds `len + 1` UTF-16 code units for `DragQueryFileW`.
        let copied = unsafe { DragQueryFileW(hdrop, idx, Some(&mut buf)) };
        if copied > 0 {
            let s = String::from_utf16_lossy(&buf[..copied as usize]);
            out.push(PathBuf::from(s));
        }
    }
    out
}
