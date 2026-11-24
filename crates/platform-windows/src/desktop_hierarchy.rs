//! Runtime Windows desktop shell hierarchy detection (`Progman` / `SHELLDLL_DefView` / `WorkerW`).

use deskr_platform::{DesktopHierarchyInfo, DesktopTopology, PlatformError};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW,
};
use windows::core::{BOOL, PCWSTR, w};

/// Pure classification of detected shell window handles into [`DesktopHierarchyInfo`].
pub fn classify_hierarchy(
    progman: Option<isize>,
    progman_defview: Option<isize>,
    progman_workerw: Option<isize>,
    split_workerw: Option<(isize, isize)>,
    listview: Option<isize>,
) -> Result<DesktopHierarchyInfo, PlatformError> {
    let Some(progman_hwnd) = progman.filter(|&h| h != 0) else {
        return Err(PlatformError::OperationFailed(
            "Progman top-level window not found".into(),
        ));
    };

    if let Some(defview) = progman_defview.filter(|&h| h != 0) {
        let child_workerw = progman_workerw.filter(|&h| h != 0);
        let topology = if child_workerw.is_some() {
            DesktopTopology::Win11RaisedProgman
        } else {
            DesktopTopology::ClassicProgman
        };
        return Ok(DesktopHierarchyInfo {
            topology,
            desktop_root_hwnd: progman_hwnd,
            progman_hwnd,
            defview_hwnd: Some(defview),
            listview_hwnd: listview.filter(|&h| h != 0),
            workerw_hwnd: child_workerw,
        });
    }

    if let Some((workerw, defview)) = split_workerw.filter(|&(w, d)| w != 0 && d != 0) {
        return Ok(DesktopHierarchyInfo {
            topology: DesktopTopology::Win10SplitWorkerW,
            desktop_root_hwnd: workerw,
            progman_hwnd,
            defview_hwnd: Some(defview),
            listview_hwnd: listview.filter(|&h| h != 0),
            workerw_hwnd: Some(workerw),
        });
    }

    Err(PlatformError::OperationFailed(
        "SHELLDLL_DefView not found under Progman or top-level WorkerW".into(),
    ))
}

/// Detects the live desktop hierarchy on the calling thread's desktop.
pub fn detect_desktop_hierarchy() -> Result<DesktopHierarchyInfo, PlatformError> {
    // SAFETY: `"Progman"` is a static null-terminated UTF-16 string; `FindWindowW` is safe.
    let progman = unsafe { FindWindowW(w!("Progman"), PCWSTR::null()) }
        .map_err(|e| PlatformError::OperationFailed(format!("FindWindowW(Progman) failed: {e}")))?;

    let progman_defview = find_child_class(progman, w!("SHELLDLL_DefView"));
    let progman_workerw = find_child_class(progman, w!("WorkerW"));

    let (split_workerw, active_defview) = if let Some(defview) = progman_defview {
        (None, Some(defview))
    } else {
        let found = find_split_workerw_host()?;
        (found, found.map(|(_, d)| d))
    };

    let listview =
        active_defview.and_then(|defview| find_child_class(defview, w!("SysListView32")));

    classify_hierarchy(
        Some(progman.0 as isize),
        progman_defview.map(|h| h.0 as isize),
        progman_workerw.map(|h| h.0 as isize),
        split_workerw.map(|(w, d)| (w.0 as isize, d.0 as isize)),
        listview.map(|h| h.0 as isize),
    )
}

fn find_child_class(parent: HWND, class_name: PCWSTR) -> Option<HWND> {
    // SAFETY: `parent` is an OS window handle and `class_name` is a static UTF-16 literal.
    unsafe { FindWindowExW(Some(parent), None, class_name, PCWSTR::null()) }
        .ok()
        .filter(|hwnd| !hwnd.0.is_null())
}

fn find_split_workerw_host() -> Result<Option<(HWND, HWND)>, PlatformError> {
    let mut found: Option<(HWND, HWND)> = None;
    let ptr = (&raw mut found) as isize;
    // SAFETY: `enum_workerw_proc` reads/writes `found` only during the synchronous `EnumWindows` call.
    let _ = unsafe { EnumWindows(Some(enum_workerw_proc), LPARAM(ptr)) };
    Ok(found)
}

// SAFETY: Invoked by `EnumWindows` with a valid `HWND` and `LPARAM` pointing to `Option<(HWND, HWND)>`.
unsafe extern "system" fn enum_workerw_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut cls = [0u16; 64];
    // SAFETY: `cls` is a writable stack buffer for the window class name.
    let len = unsafe { GetClassNameW(hwnd, &mut cls) };
    if len > 0 {
        let name = String::from_utf16_lossy(&cls[..len as usize]);
        if name == "WorkerW"
            && let Some(defview) = find_child_class(hwnd, w!("SHELLDLL_DefView"))
        {
            let slot = lparam.0 as *mut Option<(HWND, HWND)>;
            // SAFETY: `slot` originates from `find_split_workerw_host` on the same stack frame.
            unsafe {
                *slot = Some((hwnd, defview));
            }
            return BOOL(0);
        }
    }
    BOOL(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_win11_raised_progman_with_child_workerw() {
        let info = classify_hierarchy(
            Some(0x4043C),
            Some(0x1C0EBC),
            Some(0x260D30),
            None,
            Some(0x80A42),
        );
        assert_eq!(
            info,
            Ok(DesktopHierarchyInfo {
                topology: DesktopTopology::Win11RaisedProgman,
                desktop_root_hwnd: 0x4043C,
                progman_hwnd: 0x4043C,
                defview_hwnd: Some(0x1C0EBC),
                listview_hwnd: Some(0x80A42),
                workerw_hwnd: Some(0x260D30),
            })
        );
    }

    #[test]
    fn classifies_classic_progman_without_child_workerw() {
        let info = classify_hierarchy(Some(0x100), Some(0x200), None, None, Some(0x300));
        assert!(matches!(
            info.as_ref().map(|i| (i.topology, i.desktop_root_hwnd)),
            Ok((DesktopTopology::ClassicProgman, 0x100))
        ));
    }

    #[test]
    fn classifies_win10_split_workerw() {
        let info = classify_hierarchy(Some(0x100), None, None, Some((0x400, 0x200)), Some(0x300));
        assert!(matches!(
            info.as_ref()
                .map(|i| (i.topology, i.desktop_root_hwnd, i.workerw_hwnd)),
            Ok((DesktopTopology::Win10SplitWorkerW, 0x400, Some(0x400)))
        ));
    }

    #[test]
    fn errors_when_progman_or_defview_missing() {
        assert!(classify_hierarchy(None, None, None, None, None).is_err());
        assert!(classify_hierarchy(Some(0x100), None, None, None, None).is_err());
    }
}
