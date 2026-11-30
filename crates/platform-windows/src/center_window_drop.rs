//! `WM_DROPFILES` and initial DPI window-sizing helpers for `CenterWindow`.

use std::path::PathBuf;
use std::sync::mpsc;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::WM_CHAR;

use crate::center_window::CenterWindowEvent;

pub(crate) fn emit_resized_event(lparam: LPARAM, dpi: u32, tx: &mpsc::Sender<CenterWindowEvent>) {
    let w = u32::from((lparam.0 & 0xFFFF) as u16).max(1);
    let h = u32::from(((lparam.0 >> 16) & 0xFFFF) as u16).max(1);
    let _ = tx.send(CenterWindowEvent::Resized {
        width_px: w,
        height_px: h,
        dpi: dpi.max(96),
    });
}

pub(crate) fn emit_dropped_files(wparam: WPARAM, tx: &mpsc::Sender<CenterWindowEvent>) {
    let paths = extract_dropped_paths(wparam);
    if !paths.is_empty() {
        let _ = tx.send(CenterWindowEvent::FilesDropped(paths));
    }
}

pub(crate) fn emit_center_key_event(
    msg: u32,
    wparam: WPARAM,
    tx: &mpsc::Sender<CenterWindowEvent>,
) {
    if msg == WM_CHAR {
        if let Some(ch) = u32::try_from(wparam.0).ok().and_then(char::from_u32)
            && !ch.is_control()
        {
            let _ = tx.send(CenterWindowEvent::CharInput(ch));
        }
    } else {
        let vk = (wparam.0 & 0xFFFF) as u16;
        // SAFETY: `GetKeyState` queries synchronous modifier state for the current message.
        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT.0)) } < 0;
        let _ = tx.send(CenterWindowEvent::KeyDown { vk, shift });
    }
}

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

/// Scales logical DIP dimensions for `dpi` and clamps them to the monitor work area.
#[must_use]
pub fn scale_and_clamp_center_size_px(
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
    work_w_px: i32,
    work_h_px: i32,
) -> (i32, i32) {
    let eff_dpi = dpi.max(96);
    let raw_w = deskr_core::dip_to_px(width_dip.max(640) as f32, eff_dpi).max(640);
    let raw_h = deskr_core::dip_to_px(height_dip.max(480) as f32, eff_dpi).max(480);
    let max_w = work_w_px.max(640);
    let max_h = work_h_px.max(480);
    (raw_w.min(max_w), raw_h.min(max_h))
}

pub(crate) fn initial_center_size_for_hwnd(
    hwnd: HWND,
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
) -> (i32, i32) {
    // SAFETY: `MonitorFromWindow` queries nearest monitor for valid `hwnd`.
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `mi` has `cbSize` set to `size_of::<MONITORINFO>()`.
    if unsafe { GetMonitorInfoW(hmon, &raw mut mi) }.as_bool() {
        let work_w = (mi.rcWork.right - mi.rcWork.left).max(640);
        let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(480);
        return scale_and_clamp_center_size_px(width_dip, height_dip, dpi, work_w, work_h);
    }
    scale_and_clamp_center_size_px(width_dip, height_dip, dpi, i32::MAX, i32::MAX)
}
