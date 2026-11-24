//! Shared Win32 RAII guards for window class registration and `HWND` lifetime.

use std::rc::Rc;

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GWLP_USERDATA, IsWindow, RegisterClassExW, SetWindowLongPtrW, UnregisterClassW,
    WNDCLASSEXW,
};
use windows::core::PCWSTR;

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
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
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
