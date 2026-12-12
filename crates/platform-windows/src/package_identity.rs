//! Runtime MSIX / Microsoft Store package identity probe (`GetCurrentPackageFullName`).
//!
//! Uses dynamic `GetProcAddress` against `kernel32.dll` so unpackaged binaries remain
//! 100% compatible across all Windows 10 and Windows 11 builds.

use std::path::PathBuf;
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{PCSTR, s, w};

/// Runtime MSIX packaging metadata for the active process.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackageRuntimeInfo {
    /// `true` when running with an active MSIX / Microsoft Store package identity.
    pub is_packaged: bool,
    /// Full package name (e.g. `Deskr.DesktopSuite_1.0.0.0_x64__...`) when packaged.
    pub package_full_name: Option<String>,
    /// Package family name (e.g. `Deskr.DesktopSuite_...`) when packaged.
    pub package_family_name: Option<String>,
    /// Immutable MSIX install root path when packaged.
    pub package_path: Option<PathBuf>,
}

// SAFETY: Function pointer type matching AppModel `GetCurrentPackage{FullName,FamilyName,Path}`.
type FnGetCurrentPackageStr = unsafe extern "system" fn(*mut u32, *mut u16) -> u32;

static CACHED_PACKAGE_INFO: OnceLock<PackageRuntimeInfo> = OnceLock::new();

/// Returns cached runtime MSIX / Microsoft Store package identity information.
#[must_use]
pub fn current_package_info() -> &'static PackageRuntimeInfo {
    CACHED_PACKAGE_INFO.get_or_init(query_package_runtime_info)
}

/// Returns `true` when running inside a packaged MSIX / Microsoft Store container.
#[must_use]
pub fn is_store_packaged() -> bool {
    current_package_info().is_packaged
}

fn query_package_runtime_info() -> PackageRuntimeInfo {
    let full = query_kernel32_package_string(s!("GetCurrentPackageFullName"));
    let Some(package_full_name) = full else {
        return PackageRuntimeInfo::default();
    };
    let package_family_name = query_kernel32_package_string(s!("GetCurrentPackageFamilyName"));
    let package_path =
        query_kernel32_package_string(s!("GetCurrentPackagePath")).map(PathBuf::from);
    PackageRuntimeInfo {
        is_packaged: true,
        package_full_name: Some(package_full_name),
        package_family_name,
        package_path,
    }
}

fn query_kernel32_package_string(export: PCSTR) -> Option<String> {
    // SAFETY: `kernel32.dll` is always loaded in every Win32 process.
    let hmod = unsafe { GetModuleHandleW(w!("kernel32.dll")) }.ok()?;
    // SAFETY: Dynamic lookup gracefully returns `None` if an older OS lacks the export.
    let proc_addr = unsafe { GetProcAddress(hmod, export) }?;
    // SAFETY: Signature matches `GetCurrentPackage{FullName,FamilyName,Path}` (`LONG (UINT32*, PWSTR)`).
    let func: FnGetCurrentPackageStr = unsafe { std::mem::transmute(proc_addr) };

    let mut len = 0u32;
    // SAFETY: Size probe with null output pointer per AppModel Win32 contract.
    let rc = unsafe { func(&raw mut len, std::ptr::null_mut()) };
    if rc == APPMODEL_ERROR_NO_PACKAGE.0
        || (rc != ERROR_INSUFFICIENT_BUFFER.0 && rc != ERROR_SUCCESS.0)
        || len == 0
    {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    // SAFETY: `buf` holds `len` UTF-16 code units as requested by the size probe above.
    let rc2 = unsafe { func(&raw mut len, buf.as_mut_ptr()) };
    if rc2 != ERROR_SUCCESS.0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let text = String::from_utf16_lossy(&buf[..end]);
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpackaged_test_runner_reports_not_packaged() {
        let info = current_package_info();
        assert!(!info.is_packaged);
        assert!(!is_store_packaged());
        assert!(info.package_full_name.is_none());
        assert!(info.package_family_name.is_none());
    }
}
