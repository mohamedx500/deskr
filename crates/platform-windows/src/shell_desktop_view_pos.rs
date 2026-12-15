//! Native desktop cursor hit-testing, capture handoff, and targeted `IFolderView` item positioning.

use std::path::Path;

use deskr_core::{MonitorDescriptor, ShellItemIdentity, normalize_path_key};
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::{SHGDN_FORPARSING, SVGIO_ALLVIEW, SVSI_POSITIONITEM};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos, WindowFromPoint,
};

use crate::desktop_hierarchy::detect_desktop_hierarchy;
use crate::icon_extract::ComApartmentGuard;
use crate::shell_desktop_view::{
    OwnedPidl, build_filesystem_or_shortcut_identity, get_display_name, open_desktop_folder_view,
};

/// Returns the current physical cursor position on the virtual desktop.
#[must_use]
pub fn cursor_screen_pos_px() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    // SAFETY: `GetCursorPos` writes the physical virtual-screen cursor coordinates into `pt`.
    unsafe { GetCursorPos(&raw mut pt) }
        .ok()
        .map(|()| (pt.x, pt.y))
}

/// Releases any active Win32 mouse capture on this thread prior to entering modal OLE `DoDragDrop`.
pub fn release_active_mouse_capture() {
    // SAFETY: `ReleaseCapture` is safe to invoke on the current UI thread; errors are harmless when uncaptured.
    let _ = unsafe { ReleaseCapture() };
}

/// Returns `true` ONLY when `screen_px` lands directly on the uncovered native Windows Desktop
/// (`SysListView32` / `SHELLDLL_DefView` / `Progman` / `WorkerW`), and `false` if covered by
/// any open application window, taskbar, or Deskr Box.
#[must_use]
pub fn is_point_over_native_desktop(screen_px: (i32, i32)) -> bool {
    let pt = POINT {
        x: screen_px.0,
        y: screen_px.1,
    };
    // SAFETY: `WindowFromPoint` safely returns the topmost visible window containing `pt`.
    let hwnd = unsafe { WindowFromPoint(pt) };
    if hwnd.0.is_null() {
        return false;
    }
    let raw = hwnd.0 as isize;
    if let Ok(h) = detect_desktop_hierarchy()
        && (raw == h.progman_hwnd
            || h.defview_hwnd == Some(raw)
            || h.listview_hwnd == Some(raw)
            || h.workerw_hwnd == Some(raw))
    {
        return true;
    }
    let leaf_class = hwnd_class_name(hwnd);
    if !matches!(
        leaf_class.as_str(),
        "SysListView32" | "SHELLDLL_DefView" | "Progman" | "WorkerW"
    ) {
        return false;
    }
    // SAFETY: `GetAncestor(hwnd, GA_ROOT)` returns the owning top-level window for `hwnd`.
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let root_class = if root.0.is_null() {
        leaf_class
    } else {
        hwnd_class_name(root)
    };
    matches!(root_class.as_str(), "Progman" | "WorkerW")
}

/// Positions ONLY the explicitly requested desktop items via documented COM
/// `IFolderView::SelectAndPositionItems(SVSI_POSITIONITEM)` without touching any unmanaged icons
/// or modifying Explorer view flags (`FWF_AUTOARRANGE` / `FWF_SNAPTOGRID`).
pub fn position_native_desktop_items(
    targets: &[(ShellItemIdentity, (i32, i32))],
    _monitors: &[MonitorDescriptor],
) -> Result<usize, PlatformError> {
    if targets.is_empty() {
        return Ok(0);
    }
    let _com = ComApartmentGuard::init_sta()?;
    let (folder_view, shell_folder) = open_desktop_folder_view()?;
    // SAFETY: `folder_view` is a live COM `IFolderView` on this STA thread.
    let count = unsafe { folder_view.ItemCount(SVGIO_ALLVIEW) }
        .map_err(|e| PlatformError::OperationFailed(format!("IFolderView::ItemCount: {e}")))?;

    let mut owned_pidls: Vec<OwnedPidl> = Vec::new();
    let mut points: Vec<POINT> = Vec::new();
    let mut matched = vec![false; targets.len()];

    for idx in 0..count {
        // SAFETY: `idx` is within `0..count`; returned child PIDL is owned and freed by `OwnedPidl`.
        let Ok(raw_pidl) = (unsafe { folder_view.Item(idx) }) else {
            continue;
        };
        let pidl = OwnedPidl(raw_pidl);
        if pidl.0.is_null() {
            continue;
        }
        let Some(parsing_name) = get_display_name(&shell_folder, pidl.0, SHGDN_FORPARSING) else {
            continue;
        };
        if let Some(pos) = match_target_position(&parsing_name, targets, &mut matched) {
            owned_pidls.push(pidl);
            points.push(POINT { x: pos.0, y: pos.1 });
            if matched.iter().all(|&m| m) {
                break;
            }
        }
    }
    if owned_pidls.is_empty() {
        return Ok(0);
    }
    let pidl_ptrs: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> =
        owned_pidls.iter().map(|p| p.0.cast_const()).collect();
    let cidl = u32::try_from(pidl_ptrs.len()).unwrap_or(0);
    // SAFETY: `pidl_ptrs` and `points` stay alive for the synchronous `SelectAndPositionItems` call.
    unsafe {
        folder_view.SelectAndPositionItems(
            cidl,
            pidl_ptrs.as_ptr(),
            Some(points.as_ptr()),
            SVSI_POSITIONITEM.0 as u32,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("SelectAndPositionItems: {e}")))?;
    Ok(owned_pidls.len())
}

fn match_target_position(
    parsing_name: &str,
    targets: &[(ShellItemIdentity, (i32, i32))],
    matched: &mut [bool],
) -> Option<(i32, i32)> {
    let norm_live = normalize_path_key(parsing_name);
    let mut live_fid_cached = None;
    for (i, (ident, pos)) in targets.iter().enumerate() {
        if matched[i] {
            continue;
        }
        let norm_target = normalize_path_key(ident.resolvable_name());
        if !norm_target.is_empty() && norm_target == norm_live {
            matched[i] = true;
            return Some(*pos);
        }
        if let Some(target_fid) = ident.primary_file_id() {
            let live_fid = *live_fid_cached.get_or_insert_with(|| {
                if parsing_name.starts_with("::") {
                    None
                } else {
                    let p = Path::new(parsing_name);
                    let is_dir = std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
                    build_filesystem_or_shortcut_identity(p, is_dir).primary_file_id()
                }
            });
            if live_fid == Some(target_fid) {
                matched[i] = true;
                return Some(*pos);
            }
        }
    }
    None
}

fn hwnd_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    // SAFETY: `buf` is a valid writable UTF-16 buffer for `GetClassNameW`.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}
