//! Safe OLE STA lifecycle, [`WindowsDragDropHost`], and Explorer interop probes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use deskr_platform::{
    DragDropHost, DragModifiers, DragOutOutcome, DropEffect, DropEffectMask, DropTargetHandler,
    PlatformError,
};
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, HWND, LPARAM, POINTL, RPC_E_CHANGED_MODE, WPARAM,
};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, DoDragDrop,
    IDropTarget, OleInitialize, OleUninitialize,
};
use windows::Win32::System::SystemServices::{
    MK_CONTROL, MK_LBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{IShellFolder, SHBindToObject};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, HTCLIENT, HTTRANSPARENT, PostMessageW, PostThreadMessageW, SendMessageW,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST,
};
use windows_core::BOOL;

use crate::ole_data_object::{
    LIVE_DATA_OBJECT_COUNT, LIVE_FORMAT_ENUM_COUNT, create_file_drop_data_object,
};
pub use crate::ole_drag_image::FileDragResult;
use crate::ole_drag_image::{attach_shell_drag_image, try_create_shell_data_object};
use crate::ole_drop_target::{
    LIVE_DROP_SOURCE_COUNT, LIVE_DROP_TARGET_COUNT, OleDropTargetGuard, create_drop_source,
    mask_to_win32,
};
use crate::shell_desktop_view::{
    cursor_screen_pos_px, is_point_over_native_desktop, release_active_mouse_capture,
};

/// Live COM object counts tracked by `deskr-platform-windows` for zero-leak verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ComLiveCounts {
    /// Live `IDataObject` COM instances.
    pub data_objects: usize,
    /// Live `IEnumFORMATETC` COM instances.
    pub format_enums: usize,
    /// Live `IDropSource` COM instances.
    pub drop_sources: usize,
    /// Live `IDropTarget` COM instances.
    pub drop_targets: usize,
}

impl ComLiveCounts {
    /// Returns `true` when all tracked COM wrapper refcounts have dropped to `0`.
    #[must_use]
    pub const fn all_zero(&self) -> bool {
        self.data_objects == 0
            && self.format_enums == 0
            && self.drop_sources == 0
            && self.drop_targets == 0
    }
}

/// Returns current live COM object counts across `deskr` OLE wrappers.
#[must_use]
pub fn com_live_object_counts() -> ComLiveCounts {
    ComLiveCounts {
        data_objects: LIVE_DATA_OBJECT_COUNT.load(Ordering::Relaxed),
        format_enums: LIVE_FORMAT_ENUM_COUNT.load(Ordering::Relaxed),
        drop_sources: LIVE_DROP_SOURCE_COUNT.load(Ordering::Relaxed),
        drop_targets: LIVE_DROP_TARGET_COUNT.load(Ordering::Relaxed),
    }
}

/// RAII OLE single-threaded apartment guard (`OleInitialize` / `OleUninitialize`).
pub struct OleStaGuard {
    should_uninit: bool,
}

impl OleStaGuard {
    /// Initializes OLE STA on the calling UI thread, rejecting MTA conflicts.
    pub fn init() -> Result<Self, PlatformError> {
        // SAFETY: `OleInitialize(None)` initializes COM STA + OLE clipboard/drag-drop on this thread.
        let res = unsafe { OleInitialize(None) };
        if let Err(err) = res {
            if err.code() == RPC_E_CHANGED_MODE {
                return Err(PlatformError::OperationFailed(
                    "thread already initialized as MTA; OLE drag-drop requires STA".into(),
                ));
            }
            return Err(PlatformError::OperationFailed(format!(
                "OleInitialize failed: {err}"
            )));
        }
        Ok(Self {
            should_uninit: true,
        })
    }
}

impl Drop for OleStaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Matches successful `OleInitialize(None)` on this same thread.
            unsafe { OleUninitialize() };
        }
    }
}

/// Safe Windows implementation of [`DragDropHost`].
#[derive(Default)]
pub struct WindowsDragDropHost {
    targets: HashMap<isize, OleDropTargetGuard>,
}

impl WindowsDragDropHost {
    /// Runs native Windows Shell OLE `DoDragDrop` (`SHCreateDataObject` + `IDragSourceHelper`)
    /// and reports drop effect, Escape status, final screen cursor, and native-desktop hit state.
    pub fn start_file_drag_detailed(
        &mut self,
        paths: &[PathBuf],
        allowed: DropEffectMask,
    ) -> Result<FileDragResult, PlatformError> {
        run_do_drag_drop_inner(paths, allowed, false)
    }

    /// Invokes the registered `IDropTarget` for `hwnd` with a real `CF_HDROP` `IDataObject`.
    pub fn probe_registered_drop_target_roundtrip(
        &self,
        hwnd: isize,
        paths: &[PathBuf],
        modifiers: DragModifiers,
        allowed: DropEffectMask,
        screen_pt: (i32, i32),
        leave_only: bool,
    ) -> Result<DropEffect, PlatformError> {
        let guard = self.targets.get(&hwnd).ok_or_else(|| {
            PlatformError::OperationFailed(format!("hwnd {hwnd} is not registered"))
        })?;
        let data_obj = create_file_drop_data_object(paths, DROPEFFECT_COPY);
        let key_state = modifiers_to_win32(modifiers);
        let pt = POINTL {
            x: screen_pt.0,
            y: screen_pt.1,
        };
        let mut eff = mask_to_win32(allowed);
        // SAFETY: `guard.target()` and `data_obj` are live COM objects on this STA thread.
        unsafe {
            guard
                .target()
                .DragEnter(&data_obj, key_state, pt, &raw mut eff)
                .map_err(|e| PlatformError::OperationFailed(format!("DragEnter: {e}")))?;
            eff = mask_to_win32(allowed);
            guard
                .target()
                .DragOver(key_state, pt, &raw mut eff)
                .map_err(|e| PlatformError::OperationFailed(format!("DragOver: {e}")))?;
            if leave_only {
                guard
                    .target()
                    .DragLeave()
                    .map_err(|e| PlatformError::OperationFailed(format!("DragLeave: {e}")))?;
                return Ok(DropEffect::None);
            }
            eff = mask_to_win32(allowed);
            guard
                .target()
                .Drop(&data_obj, key_state, pt, &raw mut eff)
                .map_err(|e| PlatformError::OperationFailed(format!("Drop: {e}")))?;
        }
        Ok(win32_to_effect(eff))
    }
}

impl DragDropHost for WindowsDragDropHost {
    fn register_drop_target(
        &mut self,
        hwnd: isize,
        handler: Box<dyn DropTargetHandler>,
    ) -> Result<(), PlatformError> {
        if hwnd == 0 {
            return Err(PlatformError::OperationFailed("null HWND".into()));
        }
        if self.targets.contains_key(&hwnd) {
            return Err(PlatformError::OperationFailed(format!(
                "drop target already registered for hwnd {hwnd}"
            )));
        }
        let raw_hwnd = HWND(hwnd as *mut std::ffi::c_void);
        let guard = OleDropTargetGuard::register(raw_hwnd, handler)?;
        self.targets.insert(hwnd, guard);
        Ok(())
    }

    fn revoke_drop_target(&mut self, hwnd: isize) -> Result<(), PlatformError> {
        let Some(mut guard) = self.targets.remove(&hwnd) else {
            return Err(PlatformError::OperationFailed(format!(
                "drop target not registered for hwnd {hwnd}"
            )));
        };
        guard.revoke();
        Ok(())
    }

    fn start_file_drag(
        &mut self,
        paths: &[PathBuf],
        allowed: DropEffectMask,
    ) -> Result<DragOutOutcome, PlatformError> {
        run_do_drag_drop_inner(paths, allowed, false).map(|r| r.outcome)
    }
}

/// Exercises Windows Shell's real `IDropTarget` (`IShellFolder::CreateViewObject`) with `deskr`'s `IDataObject`.
pub fn probe_shell_folder_drop_target(
    folder: &Path,
    paths: &[PathBuf],
) -> Result<DropEffect, PlatformError> {
    let pidl = crate::ole_drag_image::parse_pidl_err(folder)?;
    // SAFETY: `pidl` is a valid PIDL bound to `IShellFolder`.
    let shell_folder: IShellFolder = unsafe { SHBindToObject(None, pidl.0, None) }
        .map_err(|e| PlatformError::OperationFailed(format!("SHBindToObject: {e}")))?;
    // SAFETY: Queries Windows Shell's real `IDropTarget` for `folder`.
    let shell_target: IDropTarget = unsafe { shell_folder.CreateViewObject(HWND::default()) }
        .map_err(|e| {
            PlatformError::OperationFailed(format!("CreateViewObject<IDropTarget>: {e}"))
        })?;
    let data_obj = create_file_drop_data_object(paths, DROPEFFECT_COPY);
    let pt = POINTL { x: 100, y: 100 };
    let mut eff = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
    // SAFETY: Invokes Shell's `IDropTarget::DragEnter`/`DragOver`/`DragLeave` on STA thread.
    unsafe {
        shell_target
            .DragEnter(&data_obj, MK_LBUTTON, pt, &raw mut eff)
            .map_err(|e| PlatformError::OperationFailed(format!("Shell DragEnter: {e}")))?;
        let mut over_eff = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
        shell_target
            .DragOver(MK_CONTROL | MK_LBUTTON, pt, &raw mut over_eff)
            .map_err(|e| PlatformError::OperationFailed(format!("Shell DragOver: {e}")))?;
        eff = over_eff;
        let _ = shell_target.DragLeave();
    }
    Ok(win32_to_effect(eff))
}

/// Probes `WM_NCHITTEST` at screen coordinates `(screen_x, screen_y)`, returning `(hit, htclient, httransparent)`.
#[must_use]
pub fn probe_window_nchittest(
    raw_hwnd: isize,
    screen_x: i32,
    screen_y: i32,
) -> (isize, isize, isize) {
    let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
    let lp = LPARAM(((screen_y as i16 as u16 as isize) << 16) | (screen_x as i16 as u16 as isize));
    // SAFETY: `SendMessageW(WM_NCHITTEST)` synchronously queries hit-test on `hwnd`.
    let res = unsafe { SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(lp)) };
    (res.0, HTCLIENT as isize, HTTRANSPARENT as isize)
}

/// Runs real `ole32::DoDragDrop` with a self-canceling `IDropSource` to prove zero hang / zero leaks.
pub fn run_self_canceling_do_drag_drop(
    paths: &[PathBuf],
    allowed: DropEffectMask,
) -> Result<DragOutOutcome, PlatformError> {
    // SAFETY: `GetCurrentThreadId` returns the calling STA thread ID.
    let tid = unsafe { GetCurrentThreadId() };
    let finished = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&finished);
    let waker = std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            // SAFETY: Wakes `ole32`'s modal drag message loop so `QueryContinueDrag` runs immediately.
            unsafe {
                let _ = EnumThreadWindows(
                    tid,
                    Some(wake_drag_hwnd),
                    windows::Win32::Foundation::LPARAM(0),
                );
                let _ = PostThreadMessageW(tid, WM_MOUSEMOVE, WPARAM(0), LPARAM(0));
                let _ = PostThreadMessageW(tid, WM_KEYDOWN, WPARAM(0x1B), LPARAM(0));
                let _ = PostThreadMessageW(tid, WM_LBUTTONUP, WPARAM(0), LPARAM(0));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    });
    let res = run_do_drag_drop_inner(paths, allowed, true).map(|r| r.outcome);
    finished.store(true, Ordering::Relaxed);
    let _ = waker.join();
    crate::desktop_window_state::pump_pending_messages();
    res
}

// SAFETY: Invoked synchronously by `EnumThreadWindows` to post a cancel key to any OLE drag capture window.
unsafe extern "system" fn wake_drag_hwnd(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    // SAFETY: Posting `WM_KEYDOWN(VK_ESCAPE)` / `WM_LBUTTONUP` to our own thread's window is safe.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_MOUSEMOVE, WPARAM(0), LPARAM(0));
        let _ = PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(0x1B), LPARAM(0));
        let _ = PostMessageW(Some(hwnd), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
    }
    BOOL(1)
}

fn run_do_drag_drop_inner(
    paths: &[PathBuf],
    allowed: DropEffectMask,
    cancel_immediately: bool,
) -> Result<FileDragResult, PlatformError> {
    if paths.is_empty() {
        return Err(PlatformError::OperationFailed(
            "cannot start file drag with empty path list".into(),
        ));
    }
    release_active_mouse_capture();
    let data_obj = if !cancel_immediately {
        let obj = try_create_shell_data_object(paths)
            .unwrap_or_else(|| create_file_drop_data_object(paths, DROPEFFECT_NONE));
        attach_shell_drag_image(&obj, paths);
        obj
    } else {
        create_file_drop_data_object(paths, DROPEFFECT_COPY)
    };
    let (drop_src, escaped_flag) = create_drop_source(cancel_immediately);
    let mut performed = DROPEFFECT_NONE;
    // SAFETY: `data_obj` and `drop_src` are valid COM objects on the current OLE STA thread.
    let hr = unsafe {
        DoDragDrop(
            &data_obj,
            &drop_src,
            mask_to_win32(allowed),
            &raw mut performed,
        )
    };
    let outcome = if hr == DRAGDROP_S_DROP {
        DragOutOutcome::Completed(win32_to_effect(performed))
    } else if hr == DRAGDROP_S_CANCEL {
        DragOutOutcome::Cancelled
    } else {
        hr.ok()
            .map_err(|e| PlatformError::OperationFailed(format!("DoDragDrop: {e}")))?;
        DragOutOutcome::Cancelled
    };
    let end_screen_px = cursor_screen_pos_px();
    let ended_over_native_desktop = end_screen_px.is_some_and(is_point_over_native_desktop);
    Ok(FileDragResult {
        outcome,
        escaped: escaped_flag.get(),
        end_screen_px,
        ended_over_native_desktop,
    })
}

fn modifiers_to_win32(m: DragModifiers) -> MODIFIERKEYS_FLAGS {
    let mut raw = 0u32;
    if m.ctrl {
        raw |= MK_CONTROL.0;
    }
    if m.shift {
        raw |= MK_SHIFT.0;
    }
    if m.alt {
        raw |= windows::Win32::System::Ole::MK_ALT;
    }
    if m.primary_button {
        raw |= MK_LBUTTON.0;
    }
    if m.secondary_button {
        raw |= windows::Win32::System::SystemServices::MK_RBUTTON.0;
    }
    MODIFIERKEYS_FLAGS(raw)
}

const fn win32_to_effect(eff: DROPEFFECT) -> DropEffect {
    if (eff.0 & DROPEFFECT_MOVE.0) != 0 {
        DropEffect::Move
    } else if (eff.0 & DROPEFFECT_COPY.0) != 0 {
        DropEffect::Copy
    } else if (eff.0 & DROPEFFECT_LINK.0) != 0 {
        DropEffect::Link
    } else {
        DropEffect::None
    }
}

#[cfg(test)]
#[path = "ole_drag_drop_tests.rs"]
mod tests;
