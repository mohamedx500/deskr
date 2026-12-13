//! Runtime MSIX / Microsoft Store package identity probe (`GetCurrentPackageFullName`).
//!
//! Uses dynamic `GetProcAddress` against `kernel32.dll` so unpackaged binaries remain
//! 100% compatible across all Windows 10 and Windows 11 builds.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{PCSTR, PCWSTR, s, w};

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

/// Strips Windows extended-length verbatim prefix (`\\?\`) so Win32 APIs and `CreateProcessW`
/// receive clean canonical paths without breaking long/packaged paths.
#[must_use]
pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        path.to_path_buf()
    }
}

/// Checks whether `path` exists as a non-directory file using Win32 `GetFileAttributesW` first,
/// avoiding `CreateFileW` reparse-point / WindowsApps ACL false negatives on MSIX files.
#[must_use]
pub fn file_exists_packaged_safe(path: &Path) -> bool {
    if path.is_file() {
        return true;
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| !m.is_dir()) {
        return true;
    }
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 path passed to read-only `GetFileAttributesW`.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY.0) == 0
}

/// Resolves a sibling binary or DLL (`file_name`) beside the active executable, checking both
/// `current_exe().parent()` and Windows `GetCurrentPackagePath` when running in MSIX mode.
#[must_use]
pub fn resolve_package_sibling_file(file_name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::with_capacity(4);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(strip_verbatim_prefix));
    if let Some(ref pkg_dir) = current_package_info().package_path {
        let clean_pkg = strip_verbatim_prefix(pkg_dir);
        // When packaged, prefer the actual MSIX install tree over AppExecutionAlias stubs.
        if let Some(ref dir) = exe_dir
            && dir.starts_with(&clean_pkg)
        {
            push_unique_dir(&mut dirs, dir.clone());
        }
        push_unique_dir(&mut dirs, clean_pkg);
    }
    if let Some(dir) = exe_dir {
        if let Ok(canon) = std::fs::canonicalize(&dir) {
            push_unique_dir(&mut dirs, strip_verbatim_prefix(&canon));
        }
        push_unique_dir(&mut dirs, dir);
    }
    for dir in dirs {
        let cand = dir.join(file_name);
        if file_exists_packaged_safe(&cand) {
            return Some(cand);
        }
    }
    None
}

fn push_unique_dir(dirs: &mut Vec<PathBuf>, dir: PathBuf) {
    if !dir.as_os_str().is_empty() && !dirs.contains(&dir) {
        dirs.push(dir);
    }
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
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\Program Files\WindowsApps\Deskr")),
            PathBuf::from(r"C:\Program Files\WindowsApps\Deskr")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\server\share\deskr.exe")),
            PathBuf::from(r"\\server\share\deskr.exe")
        );
        let exe = std::env::current_exe().expect("current_exe");
        assert!(file_exists_packaged_safe(&exe));
        let fname = exe
            .file_name()
            .and_then(|n| n.to_str())
            .expect("exe file name");
        assert_eq!(
            resolve_package_sibling_file(fname),
            Some(strip_verbatim_prefix(&exe))
        );
    }
}
