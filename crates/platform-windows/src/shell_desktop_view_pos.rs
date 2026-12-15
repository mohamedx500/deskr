//! Native desktop cursor hit-testing, capture handoff, and targeted `IFolderView` item positioning.

use std::path::Path;
use std::time::Instant;

use deskr_core::{MonitorDescriptor, ShellItemIdentity, normalize_path_key};
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IFolderView, IShellFolder, SHGDN_FORPARSING, SHGDN_INFOLDER, SHGDNF, SVGIO_ALLVIEW,
    SVSI_POSITIONITEM,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetClassNameW, GetCursorPos, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
    WM_SETREDRAW, WindowFromPoint,
};
use windows::core::HSTRING;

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

/// RAII guard suspending `SysListView32` redraw during `SelectAndPositionItems` so Windows 11
/// bypasses its ~250ms deferred reposition/crossfade animation and commits new positions immediately.
struct RedrawSuppressionGuard {
    listview: Option<HWND>,
    defview: Option<HWND>,
}

impl RedrawSuppressionGuard {
    fn acquire_desktop_listview() -> Self {
        let hierarchy = detect_desktop_hierarchy().ok();
        let listview = hierarchy
            .as_ref()
            .and_then(|h| h.listview_hwnd)
            .map(|raw| HWND(raw as *mut std::ffi::c_void));
        let defview = hierarchy
            .as_ref()
            .and_then(|h| h.defview_hwnd)
            .map(|raw| HWND(raw as *mut std::ffi::c_void));
        if let Some(hwnd) = listview {
            // SAFETY: Non-blocking `SendMessageTimeoutW(WM_SETREDRAW, 0)` suppresses deferred animation;
            // `Drop` unconditionally restores `WM_SETREDRAW(1)` and triggers an immediate repaint.
            let _ = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    WM_SETREDRAW,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    500,
                    None,
                )
            };
        }
        Self { listview, defview }
    }
}

impl Drop for RedrawSuppressionGuard {
    fn drop(&mut self) {
        let flags = RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN;
        if let Some(hwnd) = self.listview {
            // SAFETY: Restores `WM_SETREDRAW(1)` and synchronously flushes `SysListView32`'s surface
            // so visible DWM composition latches the updated item positions immediately.
            unsafe {
                let _ = SendMessageTimeoutW(
                    hwnd,
                    WM_SETREDRAW,
                    WPARAM(1),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    500,
                    None,
                );
                let _ = RedrawWindow(Some(hwnd), None, None, flags);
            }
        }
        if let Some(dv) = self.defview {
            // SAFETY: Repaints `SHELLDLL_DefView` container alongside `SysListView32`.
            let _ = unsafe { RedrawWindow(Some(dv), None, None, flags) };
        }
    }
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
    let t0 = Instant::now();
    let _com = ComApartmentGuard::init_sta()?;
    let (folder_view, shell_folder) = open_desktop_folder_view()?;
    let (owned_pidls, points) = collect_target_pidls(&folder_view, &shell_folder, targets)?;
    if owned_pidls.is_empty() {
        return Ok(0);
    }
    let pidl_ptrs: Vec<*const ITEMIDLIST> = owned_pidls.iter().map(|p| p.0.cast_const()).collect();
    let cidl = u32::try_from(pidl_ptrs.len()).unwrap_or(0);
    let before = pidl_ptrs
        .first()
        // SAFETY: First PIDL pointer is valid and owned by `owned_pidls`.
        .and_then(|&ptr| unsafe { folder_view.GetItemPosition(ptr) }.ok())
        .map(|p| (p.x, p.y));
    let _redraw_guard = RedrawSuppressionGuard::acquire_desktop_listview();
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
    let after = pidl_ptrs
        .first()
        // SAFETY: Round-trips Explorer's desktop thread to confirm the new coordinates committed.
        .and_then(|&ptr| unsafe { folder_view.GetItemPosition(ptr) }.ok())
        .map(|p| (p.x, p.y));
    drop(_redraw_guard);
    tracing::debug!(
        count = owned_pidls.len(),
        elapsed_ms = t0.elapsed().as_millis(),
        ?before,
        ?after,
        target = ?points.first().map(|p| (p.x, p.y)),
        "position_native_desktop_items committed synchronously"
    );
    Ok(owned_pidls.len())
}

fn collect_target_pidls(
    folder_view: &IFolderView,
    shell_folder: &IShellFolder,
    targets: &[(ShellItemIdentity, (i32, i32))],
) -> Result<(Vec<OwnedPidl>, Vec<POINT>), PlatformError> {
    let lv_origin = crate::shell_desktop_view::metrics::query_listview_client_origin_px();
    let mut owned_pidls = Vec::with_capacity(targets.len());
    let mut points = Vec::with_capacity(targets.len());
    let mut matched = vec![false; targets.len()];

    // Fast O(1) path via `IShellFolder::ParseDisplayName` avoids scanning 150+ out-of-proc items.
    for (idx, (ident, pos)) in targets.iter().enumerate() {
        if let Some(pidl) = try_parse_direct_child_pidl(folder_view, shell_folder, ident) {
            matched[idx] = true;
            owned_pidls.push(pidl);
            points.push(POINT {
                x: pos.0 - lv_origin.0,
                y: pos.1 - lv_origin.1,
            });
        }
    }
    if matched.iter().all(|&m| m) {
        return Ok((owned_pidls, points));
    }
    scan_remaining_target_pidls(
        folder_view,
        shell_folder,
        targets,
        lv_origin,
        &mut matched,
        &mut owned_pidls,
        &mut points,
    )?;
    Ok((owned_pidls, points))
}

fn try_parse_direct_child_pidl(
    folder_view: &IFolderView,
    shell_folder: &IShellFolder,
    ident: &ShellItemIdentity,
) -> Option<OwnedPidl> {
    let parse_str = match ident {
        ShellItemIdentity::VirtualShell { parsing_name, .. } => parsing_name.as_str(),
        ShellItemIdentity::FileSystem { .. } | ShellItemIdentity::Shortcut { .. } => {
            Path::new(ident.resolvable_name()).file_name()?.to_str()?
        }
    };
    let name_w = HSTRING::from(parse_str);
    let mut raw_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    // SAFETY: `shell_folder` is a live desktop `IShellFolder`; returned child PIDL is freed by `OwnedPidl`.
    unsafe {
        shell_folder.ParseDisplayName(
            HWND::default(),
            None,
            &name_w,
            None,
            &raw mut raw_pidl,
            std::ptr::null_mut(),
        )
    }
    .ok()?;
    let pidl = OwnedPidl(raw_pidl);
    if pidl.0.is_null() {
        return None;
    }
    // Verify the parsed PIDL exists in the desktop view AND matches the exact target path/CLSID.
    // SAFETY: `pidl.0` is a valid child PIDL returned by `shell_folder.ParseDisplayName`.
    unsafe { folder_view.GetItemPosition(pidl.0) }.ok()?;
    let full = get_display_name(shell_folder, pidl.0, SHGDN_FORPARSING)?;
    let rel = get_display_name(
        shell_folder,
        pidl.0,
        SHGDNF(SHGDN_FORPARSING.0 | SHGDN_INFOLDER.0),
    );
    let target_norm = normalize_path_key(ident.resolvable_name());
    let matches = !target_norm.is_empty()
        && (normalize_path_key(&full) == target_norm
            || rel
                .as_deref()
                .is_some_and(|r| normalize_path_key(r) == target_norm));
    matches.then_some(pidl)
}

fn scan_remaining_target_pidls(
    folder_view: &IFolderView,
    shell_folder: &IShellFolder,
    targets: &[(ShellItemIdentity, (i32, i32))],
    lv_origin: (i32, i32),
    matched: &mut [bool],
    owned_pidls: &mut Vec<OwnedPidl>,
    points: &mut Vec<POINT>,
) -> Result<(), PlatformError> {
    // SAFETY: `folder_view` is a live COM `IFolderView` on this STA thread.
    let count = unsafe { folder_view.ItemCount(SVGIO_ALLVIEW) }
        .map_err(|e| PlatformError::OperationFailed(format!("IFolderView::ItemCount: {e}")))?;
    for idx in 0..count {
        // SAFETY: `idx` is within `0..count`; returned child PIDL is owned and freed by `OwnedPidl`.
        let Ok(raw_pidl) = (unsafe { folder_view.Item(idx) }) else {
            continue;
        };
        let pidl = OwnedPidl(raw_pidl);
        if pidl.0.is_null() {
            continue;
        }
        let Some(parsing_name) = get_display_name(shell_folder, pidl.0, SHGDN_FORPARSING) else {
            continue;
        };
        let infolder = get_display_name(
            shell_folder,
            pidl.0,
            SHGDNF(SHGDN_FORPARSING.0 | SHGDN_INFOLDER.0),
        );
        if let Some(pos) =
            match_target_position(&parsing_name, infolder.as_deref(), targets, matched)
        {
            owned_pidls.push(pidl);
            points.push(POINT {
                x: pos.0 - lv_origin.0,
                y: pos.1 - lv_origin.1,
            });
            if matched.iter().all(|&m| m) {
                break;
            }
        }
    }
    Ok(())
}

fn match_target_position(
    parsing_name: &str,
    infolder_parsing: Option<&str>,
    targets: &[(ShellItemIdentity, (i32, i32))],
    matched: &mut [bool],
) -> Option<(i32, i32)> {
    let norm_live = normalize_path_key(parsing_name);
    let norm_rel = infolder_parsing.map(normalize_path_key).unwrap_or_default();
    let mut live_fid_cached = None;
    for (i, (ident, pos)) in targets.iter().enumerate() {
        if matched[i] {
            continue;
        }
        let norm_target = normalize_path_key(ident.resolvable_name());
        if !norm_target.is_empty()
            && (norm_target == norm_live || (!norm_rel.is_empty() && norm_target == norm_rel))
        {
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
