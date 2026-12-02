//! Deterministic desktop-layer Z-order stack computation and atomic `DeferWindowPos` commit.

use deskr_core::BoxId;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, DeferWindowPos, EndDeferWindowPos, HWND_BOTTOM, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};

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
