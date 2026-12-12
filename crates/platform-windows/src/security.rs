//! Current-user SID resolution, SDDL security descriptors, named events, and OS build metadata.

use std::sync::OnceLock;

use deskr_platform::{PlatformError, SystemMetadata};
use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
    SE_KERNEL_OBJECT,
};
use windows::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcessToken, SetEvent,
};
use windows::core::{PCWSTR, PWSTR, s, w};

use crate::win32_raii::OwnedHandle;

/// Resolves the current process token user SID string (e.g., `"S-1-5-21-..."`).
pub fn current_user_sid() -> Result<String, PlatformError> {
    let mut token = HANDLE::default();
    // SAFETY: `GetCurrentProcess()` returns a pseudo-handle; `token` receives the opened handle.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }
        .map_err(|e| PlatformError::OperationFailed(format!("OpenProcessToken failed: {e}")))?;
    let _token_guard = OwnedHandle(token);

    let mut needed = 0u32;
    // SAFETY: Queries required buffer length for `TokenUser`.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &raw mut needed) };
    if needed == 0 {
        return Err(PlatformError::OperationFailed(
            "GetTokenInformation(TokenUser) returned length 0".into(),
        ));
    }
    let word_len = (needed as usize).div_ceil(std::mem::size_of::<u64>());
    let mut aligned = vec![0u64; word_len];
    let byte_cap = u32::try_from(aligned.len() * std::mem::size_of::<u64>()).unwrap_or(needed);
    // SAFETY: `aligned` is 8-byte aligned and sized `>= needed` bytes for `TokenUser`.
    unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(aligned.as_mut_ptr().cast()),
            byte_cap,
            &raw mut needed,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("GetTokenInformation(TokenUser): {e}")))?;

    // SAFETY: `GetTokenInformation(TokenUser)` initializes `TOKEN_USER` at start of buffer.
    let token_user = unsafe { &*(aligned.as_ptr().cast::<TOKEN_USER>()) };
    let mut sid_pwstr = PWSTR::null();
    // SAFETY: `token_user.User.Sid` is valid while `aligned` lives; `sid_pwstr` is freed via `LocalFree`.
    unsafe { ConvertSidToStringSidW(token_user.User.Sid, &raw mut sid_pwstr) }.map_err(|e| {
        PlatformError::OperationFailed(format!("ConvertSidToStringSidW failed: {e}"))
    })?;
    let sid = read_pwstr_and_free(sid_pwstr);
    if sid.is_empty() {
        return Err(PlatformError::OperationFailed(
            "ConvertSidToStringSidW returned empty string".into(),
        ));
    }
    Ok(sid)
}

fn read_pwstr_and_free(pwstr: PWSTR) -> String {
    if pwstr.0.is_null() {
        return String::new();
    }
    // SAFETY: `pwstr` is a NUL-terminated UTF-16 string allocated by Windows `LocalAlloc`.
    let text = unsafe { pwstr.to_string() }.unwrap_or_default();
    // SAFETY: `pwstr.0` was allocated by `ConvertSidToStringSidW` / `ConvertSecurityDescriptor...`.
    let _ = unsafe { LocalFree(Some(HLOCAL(pwstr.0.cast()))) };
    text
}

/// Builds an SDDL string granting full access to `sid` plus Medium Integrity mandatory label.
#[must_use]
pub fn hardened_user_sddl(sid: &str) -> String {
    format!("{}S:(ML;;NRNW;;;ME)", deskr_ipc::user_pipe_sddl(sid))
}

/// RAII wrapper around a Win32 `PSECURITY_DESCRIPTOR` allocated by `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
pub struct OwnedSecurityDescriptor {
    sd: PSECURITY_DESCRIPTOR,
}

impl OwnedSecurityDescriptor {
    /// Parses an SDDL string (e.g., `"D:(A;;GA;;;S-1-5-21-...)"`) into a Win32 security descriptor.
    pub fn from_sddl(sddl: &str) -> Result<Self, PlatformError> {
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `wide` is NUL-terminated UTF-16 and `sd` receives the `LocalAlloc`-allocated descriptor.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(wide.as_ptr()),
                SDDL_REVISION_1,
                &raw mut sd,
                None,
            )
        }
        .map_err(|e| {
            PlatformError::OperationFailed(format!(
                "ConvertStringSecurityDescriptorToSecurityDescriptorW({sddl}) failed: {e}"
            ))
        })?;
        Ok(Self { sd })
    }

    /// Builds a `SECURITY_ATTRIBUTES` pointing to this descriptor (`bInheritHandle = false`).
    #[must_use]
    pub fn security_attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.sd.0,
            bInheritHandle: false.into(),
        }
    }
}

impl Drop for OwnedSecurityDescriptor {
    fn drop(&mut self) {
        if !self.sd.0.is_null() {
            // SAFETY: `self.sd.0` was allocated by `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
            let _ = unsafe { LocalFree(Some(HLOCAL(self.sd.0))) };
        }
    }
}

/// Inspects the DACL SDDL string of a kernel object handle (used by security verification tests).
pub fn query_kernel_object_dacl_sddl(handle: HANDLE) -> Result<String, PlatformError> {
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: Queries DACL security descriptor for an open kernel handle.
    let err = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&raw mut sd),
        )
    };
    if err.0 != 0 {
        return Err(PlatformError::OperationFailed(format!(
            "GetSecurityInfo failed with code {}",
            err.0
        )));
    }
    let mut out_str = PWSTR::null();
    // SAFETY: `sd` was populated by `GetSecurityInfo`; `out_str` is freed via `LocalFree`.
    let conv_res = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &raw mut out_str,
            None,
        )
    };
    if !sd.0.is_null() {
        // SAFETY: `sd.0` was allocated by `GetSecurityInfo`.
        let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
    }
    conv_res.map_err(|e| {
        PlatformError::OperationFailed(format!(
            "ConvertSecurityDescriptorToStringSecurityDescriptorW failed: {e}"
        ))
    })?;
    Ok(read_pwstr_and_free(out_str))
}

/// Named manual-reset Win32 event protected by the current user's SID ACL.
pub struct NamedCleanExitEvent {
    handle: OwnedHandle,
}

impl NamedCleanExitEvent {
    /// Creates a named manual-reset event (`Local\deskr-guard-clean-<sid>-<pid>`) initially unsignaled.
    pub fn create(name: &str, sid: &str) -> Result<Self, PlatformError> {
        let sddl = hardened_user_sddl(sid);
        let sd = OwnedSecurityDescriptor::from_sddl(&sddl)?;
        let sa = sd.security_attributes();
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `sa` points to a valid `OwnedSecurityDescriptor` for this call; `wide` is NUL-terminated.
        let handle = unsafe { CreateEventW(Some(&sa), true, false, PCWSTR(wide.as_ptr())) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateEventW({name}): {e}")))?;
        Ok(Self {
            handle: OwnedHandle(handle),
        })
    }

    /// Signals the clean-exit event so `--guard` exits cleanly without restoring defaults.
    pub fn signal(&self) -> Result<(), PlatformError> {
        // SAFETY: `self.handle.0` is a valid event handle owned by `self`.
        unsafe { SetEvent(self.handle.0) }
            .map_err(|e| PlatformError::OperationFailed(format!("SetEvent failed: {e}")))
    }
}

static CACHED_BUILD_NUM: OnceLock<u32> = OnceLock::new();

/// Returns the cached live Windows build number (e.g. `19045`, `22631`, `26100`, `26300`).
#[must_use]
pub fn current_windows_build_number() -> u32 {
    *CACHED_BUILD_NUM.get_or_init(|| deskr_core::parse_windows_build_number(&os_build_string()))
}

/// Queries the Windows build number string (`"Windows Build <CurrentBuild>.<UBR>"`) with
/// `ntdll.dll!RtlGetVersion` fallback when registry reads are blocked.
#[must_use]
pub fn os_build_string() -> String {
    let mut key = HKEY::default();
    let subkey = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    // SAFETY: `subkey` is a static UTF-16 literal; `key` receives the opened handle.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey, Some(0), KEY_READ, &raw mut key) }.0 == 0
    {
        let build = query_reg_string(key, w!("CurrentBuildNumber"));
        let ubr = query_reg_u32(key, w!("UBR")).unwrap_or(0);
        // SAFETY: `key` was opened above and is closed here.
        let _ = unsafe { RegCloseKey(key) };
        if let Some(b) = build
            && !b.trim().is_empty()
        {
            return format!("Windows Build {b}.{ubr}");
        }
    }
    if let Some(build) = query_rtl_build_number() {
        return format!("Windows Build {build}.0");
    }
    "Windows (unknown build)".to_owned()
}

#[repr(C)]
struct RtlOsVersionInfoW {
    dw_os_version_info_size: u32,
    dw_major_version: u32,
    dw_minor_version: u32,
    dw_build_number: u32,
    dw_platform_id: u32,
    sz_csd_version: [u16; 128],
}

fn query_rtl_build_number() -> Option<u32> {
    // SAFETY: `ntdll.dll` is always mapped in every Windows user-mode process.
    let ntdll = unsafe { GetModuleHandleW(w!("ntdll.dll")) }.ok()?;
    // SAFETY: Looks up `RtlGetVersion` export (immune to compatibility shim lies).
    let proc_addr = unsafe { GetProcAddress(ntdll, s!("RtlGetVersion")) }?;
    // SAFETY: Standard NT `NTSTATUS RtlGetVersion(PRTL_OSVERSIONINFOW)` signature.
    type FnRtlGetVersion = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;
    // SAFETY: `RtlGetVersion` export matches `FnRtlGetVersion` ABI on every Windows version.
    let func: FnRtlGetVersion = unsafe { std::mem::transmute(proc_addr) };
    let mut info = RtlOsVersionInfoW {
        dw_os_version_info_size: std::mem::size_of::<RtlOsVersionInfoW>() as u32,
        dw_major_version: 0,
        dw_minor_version: 0,
        dw_build_number: 0,
        dw_platform_id: 0,
        sz_csd_version: [0u16; 128],
    };
    // SAFETY: `info` has exact `dw_os_version_info_size` initialized above.
    let status = unsafe { func(&raw mut info) };
    (status == 0 && info.dw_build_number >= 10_000).then_some(info.dw_build_number)
}

fn query_reg_string(key: HKEY, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 64];
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: `key` is an open registry key and `buf` is writable UTF-16 storage.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            Some(&raw mut kind),
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut bytes),
        )
    };
    if status.0 != 0 || kind != REG_SZ {
        return None;
    }
    let len = (bytes as usize / 2).min(buf.len());
    let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn query_reg_u32(key: HKEY, name: PCWSTR) -> Option<u32> {
    let mut val = 0u32;
    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = std::mem::size_of::<u32>() as u32;
    // SAFETY: `key` is an open registry key and `val` is 4 writable bytes.
    let status = unsafe {
        RegQueryValueExW(
            key,
            name,
            None,
            Some(&raw mut kind),
            Some((&raw mut val).cast()),
            Some(&raw mut bytes),
        )
    };
    if status.0 == 0 && kind == REG_DWORD {
        Some(val)
    } else {
        None
    }
}

/// Windows implementation of [`SystemMetadata`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsSystemMetadata;

impl SystemMetadata for WindowsSystemMetadata {
    fn current_user_sid(&self) -> Result<String, PlatformError> {
        current_user_sid()
    }

    fn os_build_string(&self) -> String {
        os_build_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_current_user_sid_and_parses_sddl() {
        let sid = current_user_sid().expect("current_user_sid");
        assert!(sid.starts_with("S-1-"));
        let sddl = hardened_user_sddl(&sid);
        assert!(sddl.contains("D:(A;;GA;;;"));
        assert!(sddl.contains("S:(ML;;NRNW;;;ME)"));
        let sd = OwnedSecurityDescriptor::from_sddl(&sddl).expect("from_sddl");
        assert!(!sd.security_attributes().lpSecurityDescriptor.is_null());
        assert!(os_build_string().starts_with("Windows Build "));
    }
}
