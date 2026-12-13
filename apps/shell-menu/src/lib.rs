//! Isolated Windows 11 `IExplorerCommand` COM surrogate DLL (`deskr_shell_menu.dll`).
//!
//! Used by Deskr's Sparse MSIX package (`assets/shell_menu/AppxManifest.xml`) to render
//! `Deskr >` directly inside Windows 11's modern top-level desktop context menu.

pub mod command;
pub mod state;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};

use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, E_FAIL, E_POINTER, HINSTANCE, S_OK};
use windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::core::{BOOL, GUID, HRESULT, Interface};

use crate::command::{CLSID_DESKR_DESKTOP_MENU, DeskrClassFactory, dll_can_unload_now};

/// Standard Win32 DLL entrypoint (`DisableThreadLibraryCalls` + module handle capture).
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
        state::set_module_handle(hinst.0 as usize);
        // SAFETY: Disables unnecessary thread notifications inside `dllhost.exe`.
        let _ = unsafe { DisableThreadLibraryCalls(hinst.into()) };
    }
    BOOL(1)
}

/// Standard COM class factory export for Windows 11 File Explorer context menus.
///
/// # Safety
/// Caller provides valid `rclsid`, `riid`, and `ppv` COM pointers.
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
        // SAFETY: Parameters checked non-null above.
        unsafe {
            *ppv = std::ptr::null_mut();
            if *rclsid != CLSID_DESKR_DESKTOP_MENU {
                return CLASS_E_CLASSNOTAVAILABLE;
            }
            let factory = DeskrClassFactory::create();
            factory.query(riid, ppv)
        }
    }))
    .unwrap_or(E_FAIL)
}

/// Standard COM unload query export.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    catch_unwind(AssertUnwindSafe(dll_can_unload_now)).unwrap_or(S_OK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
    };
    use windows::Win32::UI::Shell::{
        ECF_HASSUBCOMMANDS, ECF_ISSEPARATOR, ECS_ENABLED, ECS_HIDDEN, IExplorerCommand,
    };
    use windows::core::{PCWSTR, PWSTR};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn take_pwstr(p: PWSTR) -> String {
        // SAFETY: `p` was allocated by `alloc_co_task_pwstr` using `CoTaskMemAlloc`.
        let s = unsafe { p.to_string() }.unwrap_or_default();
        // SAFETY: Frees COM task memory allocated by `GetTitle` / `GetIcon`.
        unsafe { CoTaskMemFree(Some(p.0.cast::<c_void>())) };
        s
    }

    #[test]
    fn explorer_command_root_and_subcommands_honor_liveness_and_labels() {
        let subkey = format!(r"Software\deskr_test_com_menu_{}", std::process::id());
        let sub_w = wide(&subkey);

        // 1. When no runtime state key exists, root command must report ECS_HIDDEN.
        let root: IExplorerCommand = command::DeskrRootCommand::new(&subkey).into();
        // SAFETY: Direct COM vtable calls on live local `IExplorerCommand`.
        let hidden_state = unsafe { root.GetState(None, false) }.unwrap_or(99);
        assert_eq!(hidden_state, ECS_HIDDEN.0 as u32);

        // 2. Write active state pointing to current test PID -> reports ECS_ENABLED + all 5 subcommands.
        let mut hkey = HKEY::default();
        // SAFETY: Creates isolated test subkey under HKCU.
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub_w.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &raw mut hkey,
                None,
            )
        };
        assert!(rc.is_ok());
        let set_dw = |name: &str, v: u32| {
            let nw = wide(name);
            let b = v.to_le_bytes();
            // SAFETY: Writes DWORD under open test key.
            unsafe { RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), Some(0), REG_DWORD, Some(&b)) }
        };
        let set_sz = |name: &str, v: &str| {
            let nw = wide(name);
            let vw = wide(v);
            // SAFETY: Reinterprets UTF-16 slice as bytes for `RegSetValueExW`.
            let b = unsafe { std::slice::from_raw_parts(vw.as_ptr().cast::<u8>(), vw.len() * 2) };
            // SAFETY: Writes string under open test key.
            unsafe { RegSetValueExW(hkey, PCWSTR(nw.as_ptr()), Some(0), REG_SZ, Some(b)) }
        };
        assert!(set_dw("Active", 1).is_ok());
        assert!(set_dw("HostPid", std::process::id()).is_ok());
        assert!(set_sz("TitleRoot", "Deskr").is_ok());
        assert!(set_sz("TitleCreateBox", "Create a Box").is_ok());
        assert!(set_sz("TitleToggleBoxes", "Show Boxes").is_ok());
        assert!(set_sz("TitleSettings", "Settings").is_ok());
        assert!(set_sz("TitleRestoreDefaults", "Restore Windows defaults").is_ok());
        assert!(set_sz("IconPath", r"C:\Tools\deskr.ico,0").is_ok());
        // SAFETY: Closes opened test registry handle.
        let _ = unsafe { RegCloseKey(hkey) };

        // SAFETY: Direct COM vtable calls on live local `IExplorerCommand`.
        unsafe {
            assert_eq!(
                root.GetState(None, false).unwrap_or(99),
                ECS_ENABLED.0 as u32
            );
            assert_eq!(root.GetFlags().unwrap_or(0), ECF_HASSUBCOMMANDS.0 as u32);
            assert_eq!(
                take_pwstr(root.GetTitle(None).unwrap_or(PWSTR::null())),
                "Deskr"
            );
            assert_eq!(
                take_pwstr(root.GetIcon(None).unwrap_or(PWSTR::null())),
                r"C:\Tools\deskr.ico,0"
            );

            let enum_res = root.EnumSubCommands();
            assert!(enum_res.is_ok());
            if let Ok(en) = enum_res {
                let mut slots: [Option<IExplorerCommand>; 8] = Default::default();
                let mut fetched = 0u32;
                let hr = en.Next(&mut slots, Some(&raw mut fetched));
                assert_eq!(hr, windows::Win32::Foundation::S_FALSE);
                assert_eq!(fetched, 5);

                let titles: Vec<Option<String>> = (0..5)
                    .map(|i| {
                        slots[i]
                            .as_ref()
                            .and_then(|c| c.GetTitle(None).ok())
                            .map(take_pwstr)
                    })
                    .collect();
                assert_eq!(
                    titles,
                    vec![
                        Some("Create a Box".to_owned()),
                        Some("Show Boxes".to_owned()),
                        Some("Settings".to_owned()),
                        None, // Separator
                        Some("Restore Windows defaults".to_owned()),
                    ]
                );
                let sep_flags = slots[3]
                    .as_ref()
                    .and_then(|c| c.GetFlags().ok())
                    .unwrap_or(0);
                assert_eq!(sep_flags, ECF_ISSEPARATOR.0 as u32);
            }
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()));
        }
        assert!(!state::matches_known_desktop_path(r"C:\Windows\System32"));
    }
}
