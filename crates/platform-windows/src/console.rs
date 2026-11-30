//! Parent-console attachment for CLI flags in `windows_subsystem = "windows"` builds.

use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
};

/// Attaches to an existing parent console when neither `stdout` nor `stderr` is redirected.
///
/// When launched from File Explorer or Start Menu shortcuts, `AttachConsole` returns an error
/// silently without creating or flashing any console window.
pub fn attach_parent_console_if_unredirected() {
    // SAFETY: `GetStdHandle` reads process standard handle slots without dereferencing pointers.
    let out_redirected = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) }
        .is_ok_and(|h| !h.is_invalid() && h != INVALID_HANDLE_VALUE && !h.0.is_null());
    // SAFETY: `GetStdHandle` reads process standard handle slots without dereferencing pointers.
    let err_redirected = unsafe { GetStdHandle(STD_ERROR_HANDLE) }
        .is_ok_and(|h| !h.is_invalid() && h != INVALID_HANDLE_VALUE && !h.0.is_null());
    if !out_redirected && !err_redirected {
        // SAFETY: Attaches to parent terminal console if present; never allocates a new window.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}
