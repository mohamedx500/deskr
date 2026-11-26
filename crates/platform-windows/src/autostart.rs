//! Journaled per-user Windows autostart manager (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).

use deskr_core::brand::PRODUCT_NAME;
use deskr_platform::{AutostartManager, PlatformError};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::core::PCWSTR;

const DEFAULT_RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Reads and writes per-user `HKCU\...\Run` entries (with configurable subkey for isolated tests).
#[derive(Debug, Clone)]
pub struct WindowsAutostartManager {
    subkey: String,
}

impl Default for WindowsAutostartManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsAutostartManager {
    /// Targets the standard per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` key.
    #[must_use]
    pub fn new() -> Self {
        Self {
            subkey: DEFAULT_RUN_SUBKEY.to_owned(),
        }
    }

    /// Targets an explicit `HKCU` subkey path (used strictly by isolated unit/integration tests).
    #[must_use]
    pub fn with_subkey(subkey: impl Into<String>) -> Self {
        Self {
            subkey: subkey.into(),
        }
    }

    /// Formats the canonical `--host` command line for the current executable.
    pub fn current_host_command() -> Result<String, PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::OperationFailed(format!("current_exe failed: {e}")))?;
        Ok(format!("\"{}\" --host", exe.display()))
    }

    /// Default registry value name (`"deskr"`).
    #[must_use]
    pub const fn default_entry_name() -> &'static str {
        PRODUCT_NAME
    }

    /// Removes an isolated test subkey (`Software\deskr_test_*`), leaving real `Run` untouched.
    pub fn cleanup_test_subkey(&self) {
        if self.subkey.starts_with(r"Software\deskr_test_") {
            let key_w = to_wide(&self.subkey);
            // SAFETY: Deletes only temporary test subkeys prefixed with `Software\deskr_test_`.
            let _ = unsafe {
                windows::Win32::System::Registry::RegDeleteKeyW(
                    HKEY_CURRENT_USER,
                    PCWSTR(key_w.as_ptr()),
                )
            };
        }
    }
}

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was opened/created via Win32 Registry APIs and is closed once here.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

impl AutostartManager for WindowsAutostartManager {
    fn read_run_entry(&self, name: &str) -> Result<Option<String>, PlatformError> {
        let subkey_w = to_wide(&self.subkey);
        let mut hkey = HKEY::default();
        // SAFETY: `subkey_w` is NUL-terminated UTF-16; `hkey` receives an open read-only key.
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                Some(0),
                KEY_QUERY_VALUE,
                &raw mut hkey,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if rc.is_err() {
            return Err(PlatformError::OperationFailed(format!(
                "RegOpenKeyExW('{}'): {:?}",
                self.subkey, rc
            )));
        }
        let _guard = OwnedRegKey(hkey);
        read_sz_value(hkey, name)
    }

    fn write_run_entry(&self, name: &str, command: Option<&str>) -> Result<(), PlatformError> {
        match command {
            Some(cmd) => write_sz_value(&self.subkey, name, cmd),
            None => delete_reg_value(&self.subkey, name),
        }
    }
}

fn read_sz_value(hkey: HKEY, name: &str) -> Result<Option<String>, PlatformError> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut byte_len = 0u32;
    // SAFETY: Queries required buffer byte count for `name_w` under open `hkey`.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            None,
            Some(&raw mut byte_len),
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegQueryValueExW size failed: {rc:?}"
        )));
    }
    let mut buf = vec![0u8; (byte_len as usize).max(2)];
    // SAFETY: `buf` has `byte_len` bytes allocated for reading the registry string value.
    let rc2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            Some(buf.as_mut_ptr()),
            Some(&raw mut byte_len),
        )
    };
    if rc2.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegQueryValueExW read failed: {rc2:?}"
        )));
    }
    let u16s: Vec<u16> = buf[..byte_len as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&w| w != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&u16s)))
}

fn write_sz_value(subkey: &str, name: &str, cmd: &str) -> Result<(), PlatformError> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Creates or opens `HKCU\subkey` with `KEY_SET_VALUE`.
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &raw mut hkey,
            None,
        )
    };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegCreateKeyExW failed: {rc:?}"
        )));
    }
    let _guard = OwnedRegKey(hkey);
    let name_w = to_wide(name);
    let cmd_w = to_wide(cmd);
    let bytes: &[u8] =
        // SAFETY: `cmd_w` is a live `Vec<u16>` reinterpreted as little-endian UTF-16 bytes.
        unsafe { std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), cmd_w.len() * 2) };
    let set_rc =
        // SAFETY: `hkey` is open for `KEY_SET_VALUE` and `bytes` is NUL-terminated UTF-16.
        unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(bytes)) };
    if set_rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegSetValueExW failed: {set_rc:?}"
        )));
    }
    Ok(())
}

fn delete_reg_value(subkey: &str, name: &str) -> Result<(), PlatformError> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Opens `HKCU\subkey` for `KEY_SET_VALUE` to delete `name`.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &raw mut hkey,
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegOpenKeyExW delete failed: {rc:?}"
        )));
    }
    let _guard = OwnedRegKey(hkey);
    let name_w = to_wide(name);
    // SAFETY: `hkey` is open with `KEY_SET_VALUE` and `name_w` is NUL-terminated UTF-16.
    let del_rc: WIN32_ERROR = unsafe { RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr())) };
    if del_rc.is_ok() || del_rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(PlatformError::OperationFailed(format!(
            "RegDeleteValueW failed: {del_rc:?}"
        )))
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Registry::RegDeleteKeyW;

    use super::*;

    #[test]
    fn isolated_registry_autostart_roundtrip_leaves_zero_residue() {
        let test_subkey = format!(r"Software\deskr_test_autostart_{}", std::process::id());
        let mgr = WindowsAutostartManager::with_subkey(&test_subkey);

        assert_eq!(mgr.read_run_entry("deskr").expect("empty read"), None);
        mgr.write_run_entry("deskr", Some("\"C:\\deskr.exe\" --host"))
            .expect("write");
        assert_eq!(
            mgr.read_run_entry("deskr").expect("read back"),
            Some("\"C:\\deskr.exe\" --host".to_owned())
        );
        mgr.write_run_entry("deskr", None).expect("delete");
        assert_eq!(mgr.read_run_entry("deskr").expect("after delete"), None);

        let key_w = to_wide(&test_subkey);
        // SAFETY: Removes our temporary test-only `HKCU\Software\deskr_test_autostart_*` key.
        let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr())) };
    }
}
