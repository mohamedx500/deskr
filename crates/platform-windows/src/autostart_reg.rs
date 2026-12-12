//! Low-level `HKCU` registry helpers backing [`crate::autostart::WindowsAutostartManager`].

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE,
    REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was opened/created via Win32 Registry APIs and is closed once here.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

pub(crate) fn delete_hkcu_key(subkey: &str) {
    let key_w = to_wide(subkey);
    // SAFETY: Deletes only caller-validated temporary test subkeys prefixed with `Software\deskr_test_`.
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr())) };
}

fn open_hkcu_read(subkey: &str) -> Result<Option<OwnedRegKey>, PlatformError> {
    let subkey_w = to_wide(subkey);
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
            "RegOpenKeyExW('{subkey}'): {rc:?}"
        )));
    }
    Ok(Some(OwnedRegKey(hkey)))
}

pub(crate) fn read_sz_from_subkey(
    subkey: &str,
    name: &str,
) -> Result<Option<String>, PlatformError> {
    let Some(guard) = open_hkcu_read(subkey)? else {
        return Ok(None);
    };
    let Some(buf) = read_raw_value(guard.0, name)? else {
        return Ok(None);
    };
    let u16s: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&w| w != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&u16s)))
}

pub(crate) fn read_binary_from_subkey(
    subkey: &str,
    name: &str,
) -> Result<Option<Vec<u8>>, PlatformError> {
    let Some(guard) = open_hkcu_read(subkey)? else {
        return Ok(None);
    };
    read_raw_value(guard.0, name)
}

fn read_raw_value(hkey: HKEY, name: &str) -> Result<Option<Vec<u8>>, PlatformError> {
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
            "RegQueryValueExW size: {rc:?}"
        )));
    }
    let mut buf = vec![0u8; (byte_len as usize).max(2)];
    // SAFETY: `buf` has `byte_len` bytes allocated for reading the registry value.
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
            "RegQueryValueExW read: {rc2:?}"
        )));
    }
    buf.truncate(byte_len as usize);
    Ok(Some(buf))
}

fn create_hkcu_write(subkey: &str) -> Result<OwnedRegKey, PlatformError> {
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
            "RegCreateKeyExW('{subkey}'): {rc:?}"
        )));
    }
    Ok(OwnedRegKey(hkey))
}

pub(crate) fn write_sz_value(subkey: &str, name: &str, cmd: &str) -> Result<(), PlatformError> {
    let guard = create_hkcu_write(subkey)?;
    let name_w = to_wide(name);
    let cmd_w = to_wide(cmd);
    let bytes: &[u8] =
        // SAFETY: `cmd_w` is a live `Vec<u16>` reinterpreted as little-endian UTF-16 bytes.
        unsafe { std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), cmd_w.len() * 2) };
    // SAFETY: `guard.0` is open for `KEY_SET_VALUE` and `bytes` is NUL-terminated UTF-16.
    let rc = unsafe {
        RegSetValueExW(
            guard.0,
            PCWSTR(name_w.as_ptr()),
            Some(0),
            REG_SZ,
            Some(bytes),
        )
    };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegSetValueExW(REG_SZ): {rc:?}"
        )));
    }
    Ok(())
}

pub(crate) fn write_binary_value(
    subkey: &str,
    name: &str,
    data: &[u8],
) -> Result<(), PlatformError> {
    let guard = create_hkcu_write(subkey)?;
    let name_w = to_wide(name);
    // SAFETY: `guard.0` is open for `KEY_SET_VALUE` and `data` is a valid byte slice.
    let rc = unsafe {
        RegSetValueExW(
            guard.0,
            PCWSTR(name_w.as_ptr()),
            Some(0),
            REG_BINARY,
            Some(data),
        )
    };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegSetValueExW(REG_BINARY): {rc:?}"
        )));
    }
    Ok(())
}

pub(crate) fn delete_reg_value(subkey: &str, name: &str) -> Result<(), PlatformError> {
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
            "RegOpenKeyExW delete: {rc:?}"
        )));
    }
    let guard = OwnedRegKey(hkey);
    let name_w = to_wide(name);
    // SAFETY: `guard.0` is open with `KEY_SET_VALUE` and `name_w` is NUL-terminated UTF-16.
    let del_rc: WIN32_ERROR = unsafe { RegDeleteValueW(guard.0, PCWSTR(name_w.as_ptr())) };
    if del_rc.is_ok() || del_rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(PlatformError::OperationFailed(format!(
            "RegDeleteValueW: {del_rc:?}"
        )))
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
