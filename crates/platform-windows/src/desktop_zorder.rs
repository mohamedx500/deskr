//! Deterministic desktop-layer Z-order stack computation and atomic `DeferWindowPos` commit.

use deskr_core::BoxId;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos, EnumWindows, GWL_EXSTYLE,
    GetWindowLongPtrW, HWND_BOTTOM, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

/// Ordered desktop-layer Z-order target passed from top to bottom strictly below all normal apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopZLayerEntry {
    /// Desktop Box surface (highest desktop layer, above Widgets and `UnboxedDesktopOverlay`).
    Box(BoxId),
    /// Desktop Widget surface (strictly above `UnboxedDesktopOverlay`, below Boxes).
    Widget(BoxId),
    /// Transparent unboxed desktop icon overlay (strictly below all Widgets and Boxes).
    UnboxedOverlay,
    /// Invisible empty-desktop backdrop (below `UnboxedOverlay`, above live wallpaper).
    Backdrop,
    /// Hardware-accelerated live video wallpaper surface (lowest Deskr surface, directly above native wallpaper).
    LiveWallpaper,
}

/// Computes the exact top-to-bottom pin order guaranteeing:
/// `Wallpaper < LiveWallpaper < Backdrop < UnboxedDesktopOverlay < Widgets < Boxes < Normal Apps`.
#[must_use]
pub fn compute_desktop_z_order_pin_sequence(
    boxes_bottom_to_top: &[BoxId],
    widgets_bottom_to_top: &[BoxId],
    has_unboxed_overlay: bool,
    has_backdrop: bool,
) -> Vec<DesktopZLayerEntry> {
    compute_desktop_z_order_pin_sequence_full(
        boxes_bottom_to_top,
        widgets_bottom_to_top,
        has_unboxed_overlay,
        has_backdrop,
        false,
    )
}

/// Computes the full top-to-bottom pin order including an optional live wallpaper surface.
#[must_use]
pub fn compute_desktop_z_order_pin_sequence_full(
    boxes_bottom_to_top: &[BoxId],
    widgets_bottom_to_top: &[BoxId],
    has_unboxed_overlay: bool,
    has_backdrop: bool,
    has_live_wallpaper: bool,
) -> Vec<DesktopZLayerEntry> {
    let mut seq = Vec::with_capacity(boxes_bottom_to_top.len() + widgets_bottom_to_top.len() + 3);
    for &id in boxes_bottom_to_top.iter().rev() {
        seq.push(DesktopZLayerEntry::Box(id));
    }
    for &id in widgets_bottom_to_top.iter().rev() {
        seq.push(DesktopZLayerEntry::Widget(id));
    }
    if has_unboxed_overlay {
        seq.push(DesktopZLayerEntry::UnboxedOverlay);
    }
    if has_backdrop {
        seq.push(DesktopZLayerEntry::Backdrop);
    }
    if has_live_wallpaper {
        seq.push(DesktopZLayerEntry::LiveWallpaper);
    }
    seq
}

/// Atomically commits `chain_top_to_bottom` beneath all normal application windows via `DeferWindowPos`.
///
/// The first HWND is placed at `HWND_BOTTOM` (below every normal app window), and each subsequent
/// HWND is chained strictly beneath the preceding one in a single DWM composition transaction.
pub(crate) fn commit_atomic_bottom_chain(chain_top_to_bottom: &[HWND]) {
    if chain_top_to_bottom.is_empty() {
        return;
    }
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: Allocates Win32 HDWP batch for same-thread desktop-layer surfaces.
    let Ok(mut hdwp) = (unsafe { BeginDeferWindowPos(chain_top_to_bottom.len() as i32) }) else {
        fallback_pin_bottom_sequential(chain_top_to_bottom);
        return;
    };
    let mut prev = HWND_BOTTOM;
    for &hwnd in chain_top_to_bottom {
        // SAFETY: Places `chain[0]` at `HWND_BOTTOM` and each subsequent `hwnd` strictly beneath `prev`.
        match unsafe { DeferWindowPos(hdwp, hwnd, Some(prev), 0, 0, 0, 0, flags) } {
            Ok(next) => {
                hdwp = next;
                prev = hwnd;
            }
            Err(_) => {
                fallback_pin_bottom_sequential(chain_top_to_bottom);
                return;
            }
        }
    }
    // SAFETY: Atomically commits all desktop Z-order updates in a single DWM transaction.
    if unsafe { EndDeferWindowPos(hdwp) }.is_err() {
        fallback_pin_bottom_sequential(chain_top_to_bottom);
    }
}

fn fallback_pin_bottom_sequential(chain_top_to_bottom: &[HWND]) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    for &hwnd in chain_top_to_bottom {
        // SAFETY: Sequential `HWND_BOTTOM` pin preserves strict top-to-bottom order.
        let _ = unsafe { SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, flags) };
    }
}

struct StackScan<'a> {
    progman: isize,
    boxes: &'a [isize],
    widgets: &'a [isize],
    overlay: Option<isize>,
    backdrop: Option<isize>,
    visible_idx: usize,
    progman_idx: Option<usize>,
    lowest_app_idx: Option<usize>,
    box_positions: Vec<(isize, usize)>,
    widget_positions: Vec<usize>,
    overlay_idx: Option<usize>,
    backdrop_idx: Option<usize>,
}

/// Checks in a single read-only `EnumWindows` pass whether all visible Deskr surfaces already
/// satisfy `Normal Apps > Boxes > Widgets > UnboxedOverlay > Backdrop > Progman` (and optionally
/// that `required_top_box` is already topmost among visible Boxes).
pub(crate) fn is_desktop_stack_z_order_valid(
    progman_hwnd: isize,
    box_hwnds: &[isize],
    required_top_box: Option<isize>,
    widget_hwnds: &[isize],
    overlay_hwnd: Option<isize>,
    backdrop_hwnd: Option<isize>,
) -> bool {
    let mut scan = StackScan {
        progman: progman_hwnd,
        boxes: box_hwnds,
        widgets: widget_hwnds,
        overlay: overlay_hwnd.filter(|&h| h != 0),
        backdrop: backdrop_hwnd.filter(|&h| h != 0),
        visible_idx: 0,
        progman_idx: None,
        lowest_app_idx: None,
        box_positions: Vec::with_capacity(box_hwnds.len()),
        widget_positions: Vec::with_capacity(widget_hwnds.len()),
        overlay_idx: None,
        backdrop_idx: None,
    };
    let ptr = (&raw mut scan) as isize;
    // SAFETY: `enum_stack_scan_proc` accesses `scan` exclusively during synchronous `EnumWindows`.
    let _ = unsafe { EnumWindows(Some(enum_stack_scan_proc), LPARAM(ptr)) };
    validate_stack_indices(
        progman_hwnd != 0,
        scan.progman_idx,
        scan.lowest_app_idx,
        &scan.box_positions,
        required_top_box,
        &scan.widget_positions,
        scan.overlay_idx,
        scan.backdrop_idx,
    )
}

// SAFETY: Synchronous `EnumWindows` callback reading `StackScan` on the caller stack.
unsafe extern "system" fn enum_stack_scan_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `IsWindowVisible` safely inspects any enumerated `HWND`.
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return BOOL(1);
    }
    // SAFETY: `lparam` points to `StackScan` alive for the synchronous `EnumWindows` call.
    let scan = unsafe { &mut *(lparam.0 as *mut StackScan<'_>) };
    let raw = hwnd.0 as isize;
    let idx = scan.visible_idx;
    scan.visible_idx += 1;

    if scan.progman != 0 && raw == scan.progman {
        scan.progman_idx = Some(idx);
    } else if scan.boxes.contains(&raw) {
        scan.box_positions.push((raw, idx));
    } else if scan.widgets.contains(&raw) {
        scan.widget_positions.push(idx);
    } else if scan.overlay == Some(raw) {
        scan.overlay_idx = Some(idx);
    } else if scan.backdrop == Some(raw) {
        scan.backdrop_idx = Some(idx);
    } else if scan.progman_idx.is_none() {
        // SAFETY: `GetWindowLongPtrW` reads extended styles to classify normal app windows.
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex & WS_EX_TOOLWINDOW.0) == 0 {
            scan.lowest_app_idx = Some(idx);
        }
    }
    BOOL(1)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn validate_stack_indices(
    require_progman: bool,
    progman_idx: Option<usize>,
    lowest_app_idx: Option<usize>,
    box_positions: &[(isize, usize)],
    required_top_box: Option<isize>,
    widget_positions: &[usize],
    overlay_idx: Option<usize>,
    backdrop_idx: Option<usize>,
) -> bool {
    let min_box = box_positions.iter().map(|&(_, i)| i).min();
    let max_box = box_positions.iter().map(|&(_, i)| i).max();
    let min_wid = widget_positions.iter().copied().min();
    let max_wid = widget_positions.iter().copied().max();
    let all_layers = [
        min_box,
        max_box,
        min_wid,
        max_wid,
        overlay_idx,
        backdrop_idx,
    ];
    let Some(topmost_deskr) = all_layers.into_iter().flatten().min() else {
        return true;
    };
    let Some(bottommost_deskr) = all_layers.into_iter().flatten().max() else {
        return true;
    };
    if require_progman && progman_idx.is_none() {
        return false;
    }
    if progman_idx.is_some_and(|p| bottommost_deskr >= p) {
        return false;
    }
    if lowest_app_idx.is_some_and(|app| topmost_deskr <= app) {
        return false;
    }
    if let (Some(req), Some(top_b)) = (required_top_box, min_box)
        && let Some(&(_, req_idx)) = box_positions.iter().find(|&&(h, _)| h == req)
        && req_idx != top_b
    {
        return false;
    }
    let layer_bounds = [
        max_box.zip(min_wid),
        max_box.zip(overlay_idx),
        max_box.zip(backdrop_idx),
        max_wid.zip(overlay_idx),
        max_wid.zip(backdrop_idx),
        overlay_idx.zip(backdrop_idx),
    ];
    layer_bounds
        .into_iter()
        .flatten()
        .all(|(upper, lower)| upper < lower)
}

#[cfg(test)]
pub(crate) fn lock_live_zorder_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
