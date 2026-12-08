//! Isolated Windows 11 XAML Diagnostics TAP DLL (`deskr-xaml-styler.dll`).
//!
//! Uses Microsoft's documented `InitializeXamlDiagnosticsEx` + `IXamlDiagnostics` + `IVisualTreeService3`
//! (zero hardcoded binary offsets, zero raw assembly hooking, zero file patching).

pub mod brush_ops;
pub mod com_site;
pub mod folder_canvas;
pub mod folder_morph;
pub mod folder_morph_anim;
pub mod host_attach;
pub mod layout_tracker;
pub mod pipe_client;
pub mod profiles;
pub mod protocol;
pub mod styler;
pub mod ui_dispatch;
pub mod xaml_om;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, E_FAIL, E_POINTER, HINSTANCE, S_OK,
};
use windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::core::{BOOL, GUID, HRESULT};

use crate::com_site::{TapClassFactory, dll_can_unload_now_impl};
use crate::xaml_om::{CLSID_DESKR_XAML_TAP, IID_ICLASSFACTORY, IID_IUNKNOWN};

/// Standard Win32 DLL entrypoint (`DisableThreadLibraryCalls` on attach).
///
/// # Safety
/// Invoked by Windows loader with valid `HINSTANCE`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    hinst: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        // SAFETY: Prevents unnecessary DLL_THREAD_ATTACH/DETACH notifications inside Explorer.
        let _ = unsafe { DisableThreadLibraryCalls(hinst.into()) };
    }
    BOOL(1)
}

/// Standard COM class factory export invoked by `Windows.UI.Xaml.dll` during `InitializeXamlDiagnosticsEx`.
///
/// # Safety
/// Caller supplies valid `rclsid`, `riid`, and `ppv` COM pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: Valid non-null COM parameters.
        unsafe {
            *ppv = std::ptr::null_mut();
            if *rclsid != CLSID_DESKR_XAML_TAP {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            if *riid != IID_ICLASSFACTORY && *riid != IID_IUNKNOWN {
                return windows::Win32::Foundation::E_NOINTERFACE;
            }
            *ppv = TapClassFactory::new_raw();
            S_OK
        }
    }))
    .unwrap_or(E_FAIL)
}

/// Standard COM unload query export returning `S_OK` only after clean detach and zero active refs.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    catch_unwind(AssertUnwindSafe(dll_can_unload_now_impl)).unwrap_or(S_OK)
}
