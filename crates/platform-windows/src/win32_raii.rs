//! Shared Win32 RAII guards for window class registration and `HWND` lifetime.

use std::rc::Rc;

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, DestroyWindow, GWLP_USERDATA, HCURSOR, HTCLIENT, IDC_ARROW, IsWindow, LoadCursorW,
    RegisterClassExW, SetCursor, SetWindowLongPtrW, UnregisterClassW, WNDCLASSEXW,
};
use windows::core::{PCWSTR, PWSTR};

/// Loads the shared Windows standard arrow cursor (`IDC_ARROW`) without owning it.
pub(crate) fn load_arrow_cursor() -> HCURSOR {
    // SAFETY: `IDC_ARROW` is a shared system cursor; Win32 manages its lifetime.
    unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default()
}

/// Explicitly sets `IDC_ARROW` on `WM_SETCURSOR` for `HTCLIENT`, letting non-client areas fall through.
pub(crate) fn handle_client_setcursor(lparam: LPARAM) -> Option<LRESULT> {
    let hit_code = u32::from((lparam.0 & 0xFFFF) as u16);
    if hit_code == HTCLIENT {
        let cur = load_arrow_cursor();
        if !cur.0.is_null() {
            // SAFETY: Sets the shared standard arrow cursor over our window's client area.
            unsafe { SetCursor(Some(cur)) };
        }
        return Some(LRESULT(1));
    }
    None
}

// SAFETY: Standard Win32 window procedure function pointer signature.
pub type WndProcFn = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

pub struct RegisteredClass {
    hinstance: HINSTANCE,
    class_name_w: Vec<u16>,
}

impl RegisteredClass {
    pub fn register(class_name: &str, wndproc: WndProcFn) -> Result<Self, PlatformError> {
        let class_name_w: Vec<u16> = class_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `GetModuleHandleW(None)` retrieves the current process module handle.
        let hmodule = unsafe { GetModuleHandleW(None) }
            .map_err(|e| PlatformError::OperationFailed(format!("GetModuleHandleW failed: {e}")))?;
        let hinstance: HINSTANCE = hmodule.into();
        let wc = WNDCLASSEXW {
            cbSize: u32::try_from(std::mem::size_of::<WNDCLASSEXW>())
                .map_err(|e| PlatformError::OperationFailed(format!("WNDCLASSEXW size: {e}")))?,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            hCursor: load_arrow_cursor(),
            lpszClassName: PCWSTR(class_name_w.as_ptr()),
            ..Default::default()
        };
        // SAFETY: `wc` is valid and `class_name_w` is null-terminated UTF-16.
        if unsafe { RegisterClassExW(&wc) } == 0 {
            return Err(PlatformError::OperationFailed(format!(
                "RegisterClassExW({class_name}) failed"
            )));
        }
        Ok(Self {
            hinstance,
            class_name_w,
        })
    }

    pub const fn hinstance(&self) -> HINSTANCE {
        self.hinstance
    }

    pub fn class_pcwstr(&self) -> PCWSTR {
        PCWSTR(self.class_name_w.as_ptr())
    }
}

impl Drop for RegisteredClass {
    fn drop(&mut self) {
        let cls = PCWSTR(self.class_name_w.as_ptr());
        // SAFETY: `class_name_w` was registered with `self.hinstance` and all its windows drop first.
        let _ = unsafe { UnregisterClassW(cls, Some(self.hinstance)) };
    }
}

pub struct OwnedHwnd {
    hwnd: HWND,
    // Field drop order: `hwnd` is destroyed in `OwnedHwnd::drop` BEFORE `_class` drops.
    _class: RegisteredClass,
}

impl OwnedHwnd {
    pub fn attach_state<T>(hwnd: HWND, class: RegisteredClass, state: &Rc<T>) -> Self {
        let raw = Rc::into_raw(Rc::clone(state));
        // SAFETY: `hwnd` is newly created on this UI thread and `WM_NCDESTROY` reclaims this `Rc`.
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw as isize) };
        Self {
            hwnd,
            _class: class,
        }
    }

    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for OwnedHwnd {
    fn drop(&mut self) {
        // SAFETY: `IsWindow` safely checks whether the OS has not already destroyed `self.hwnd`.
        if unsafe { IsWindow(Some(self.hwnd)).as_bool() } {
            // SAFETY: `DestroyWindow` triggers `WM_NCDESTROY`, which reclaims `GWLP_USERDATA` `Rc`.
            let _ = unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

pub(crate) struct OwnedHandle(pub(crate) HANDLE);

// SAFETY: Win32 file, directory, and event kernel handles may be moved across threads.
unsafe impl Send for OwnedHandle {}
// SAFETY: Win32 kernel objects used with `WaitForMultipleObjects`/`SetEvent`/`CancelIoEx` are thread-safe.
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an exclusively owned Win32 kernel handle.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

pub(crate) struct OwnedEvent(OwnedHandle);

impl OwnedEvent {
    pub fn new_manual_reset(initial_state: bool) -> Result<Self, PlatformError> {
        // SAFETY: Creating an unnamed manual-reset Win32 event object with default security.
        let handle = unsafe { CreateEventW(None, true, initial_state, None) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateEventW failed: {e}")))?;
        Ok(Self(OwnedHandle(handle)))
    }

    pub const fn raw(&self) -> HANDLE {
        self.0.0
    }

    pub fn set(&self) -> Result<(), PlatformError> {
        // SAFETY: `self.0.0` is a valid event handle owned by `self`.
        unsafe { SetEvent(self.0.0) }
            .map_err(|e| PlatformError::OperationFailed(format!("SetEvent failed: {e}")))
    }

    pub fn reset(&self) -> Result<(), PlatformError> {
        // SAFETY: `self.0.0` is a valid event handle owned by `self`.
        unsafe { ResetEvent(self.0.0) }
            .map_err(|e| PlatformError::OperationFailed(format!("ResetEvent failed: {e}")))
    }
}

pub(crate) struct CoTaskMemGuard(pub(crate) PWSTR);

impl Drop for CoTaskMemGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0` was allocated by COM (`SHGetKnownFolderPath`) and is freed once.
            unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::WindowsAndMessaging::HTLEFT;

    use super::*;

    #[test]
    fn client_setcursor_handles_htclient_and_defers_non_client_areas() {
        assert!(!load_arrow_cursor().0.is_null());
        assert_eq!(
            handle_client_setcursor(LPARAM(HTCLIENT as isize)),
            Some(LRESULT(1))
        );
        assert_eq!(handle_client_setcursor(LPARAM(HTLEFT as isize)), None);
    }
}
