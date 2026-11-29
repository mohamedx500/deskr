//! Documented Win32 `IFileOpenDialog` pickers for `--center` (`M2.2`–`M2.4`).

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
    IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR};

use crate::win32_raii::CoTaskMemGuard;

struct StaComGuard(bool);
impl StaComGuard {
    fn enter() -> Self {
        // SAFETY: Initializes COM STA for `IFileOpenDialog` if not already initialized.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}
impl Drop for StaComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Opens a native folder picker dialog (`FOS_PICKFOLDERS`).
#[must_use]
pub fn pick_folder_dialog(owner_hwnd: isize, title: &str) -> Option<String> {
    let _com = StaComGuard::enter();
    let dlg = create_dialog(
        title,
        FOS_PICKFOLDERS.0 | FOS_PATHMUSTEXIST.0 | FOS_FORCEFILESYSTEM.0,
    )?;
    let hwnd = HWND(owner_hwnd as *mut c_void);
    // SAFETY: `Show` runs the modal OS dialog owned by `hwnd` on the UI thread.
    if unsafe { dlg.Show(Some(hwnd)) }.is_err() {
        return None;
    }
    // SAFETY: `GetResult` yields the chosen `IShellItem` after `Show` succeeds.
    let item = unsafe { dlg.GetResult() }.ok()?;
    shell_item_fs_path(&item)
}

/// Opens a native single-file picker dialog with `(filter_name, filter_spec)` (e.g. `*.cur;*.ani;*.svg`).
#[must_use]
pub fn pick_open_file_dialog(
    owner_hwnd: isize,
    title: &str,
    filter_name: &str,
    filter_spec: &str,
) -> Option<String> {
    let _com = StaComGuard::enter();
    let dlg = create_dialog(title, FOS_PATHMUSTEXIST.0 | FOS_FORCEFILESYSTEM.0)?;
    apply_filter(&dlg, filter_name, filter_spec);
    let hwnd = HWND(owner_hwnd as *mut c_void);
    // SAFETY: `Show` runs the modal OS dialog owned by `hwnd` on the UI thread.
    if unsafe { dlg.Show(Some(hwnd)) }.is_err() {
        return None;
    }
    // SAFETY: `GetResult` yields the chosen `IShellItem` after `Show` succeeds.
    let item = unsafe { dlg.GetResult() }.ok()?;
    shell_item_fs_path(&item)
}

/// Opens a native multi-file picker dialog (`FOS_ALLOWMULTISELECT`).
#[must_use]
pub fn pick_open_files_dialog(
    owner_hwnd: isize,
    title: &str,
    filter_name: &str,
    filter_spec: &str,
) -> Vec<String> {
    let _com = StaComGuard::enter();
    let Some(dlg) = create_dialog(
        title,
        FOS_PATHMUSTEXIST.0 | FOS_FORCEFILESYSTEM.0 | FOS_ALLOWMULTISELECT.0,
    ) else {
        return Vec::new();
    };
    apply_filter(&dlg, filter_name, filter_spec);
    let hwnd = HWND(owner_hwnd as *mut c_void);
    // SAFETY: `Show` runs the modal OS dialog owned by `hwnd` on the UI thread.
    if unsafe { dlg.Show(Some(hwnd)) }.is_err() {
        return Vec::new();
    }
    // SAFETY: `GetResults` returns selected `IShellItemArray` after `Show` succeeds.
    let Ok(arr) = (unsafe { dlg.GetResults() }) else {
        return Vec::new();
    };
    // SAFETY: Queries item count on valid `IShellItemArray`.
    let count = unsafe { arr.GetCount() }.unwrap_or(0);
    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: `idx < count` accesses a valid `IShellItem`.
        if let Ok(item) = unsafe { arr.GetItemAt(idx) }
            && let Some(p) = shell_item_fs_path(&item)
        {
            out.push(p);
        }
    }
    out
}

fn create_dialog(title: &str, flags: u32) -> Option<IFileOpenDialog> {
    let clsid = &FileOpenDialog;
    // SAFETY: `FileOpenDialog` is the documented Vista+ Shell COM coclass.
    let res = unsafe { CoCreateInstance(clsid, None, CLSCTX_ALL) };
    let dlg: IFileOpenDialog = res.ok()?;
    // SAFETY: Reads current options and adds caller `flags`.
    let opts = unsafe { dlg.GetOptions() }.ok()?;
    // SAFETY: Applies combined `FILEOPENDIALOGOPTIONS` bitflags.
    unsafe { dlg.SetOptions(opts | windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS(flags)) }
        .ok()?;
    let title_w = HSTRING::from(title);
    // SAFETY: `title_w` is valid UTF-16 for `SetTitle`.
    let _ = unsafe { dlg.SetTitle(&title_w) };
    Some(dlg)
}

fn apply_filter(dlg: &IFileOpenDialog, name: &str, spec: &str) {
    let name_w = HSTRING::from(name);
    let spec_w = HSTRING::from(spec);
    let filters = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(name_w.as_ptr()),
        pszSpec: PCWSTR(spec_w.as_ptr()),
    }];
    // SAFETY: `filters` and underlying `HSTRING`s stay alive across `SetFileTypes`.
    let _ = unsafe { dlg.SetFileTypes(&filters) };
}

fn shell_item_fs_path(item: &IShellItem) -> Option<String> {
    // SAFETY: `GetDisplayName(SIGDN_FILESYSPATH)` allocates a UTF-16 string freed via `CoTaskMemGuard`.
    let raw = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
    let guard = CoTaskMemGuard(raw);
    // SAFETY: `guard.0` is valid NUL-terminated UTF-16 while `guard` is alive.
    let text = unsafe { guard.0.to_string() }.ok()?;
    (!text.trim().is_empty()).then_some(text)
}
