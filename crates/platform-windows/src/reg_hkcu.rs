//! Shared safe `HKEY_CURRENT_USER` registry helpers for per-user cursors and personalization.

use deskr_platform::PlatformError;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW,
    RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

pub(crate) struct OwnedRegKey(pub(crate) HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closes open `HKEY` once on scope exit.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn delete_test_subkey(subkey: &str) {
    if subkey.starts_with(r"Software\deskr_test_") {
        let _ = delete_tree(subkey);
    }
}

pub(crate) fn delete_tree(subkey: &str) -> Result<(), PlatformError> {
    let w = to_wide(subkey);
    // SAFETY: Recursively removes `HKCU\subkey` and its child keys if present.
    let rc = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())) };
    if rc.is_err() && rc != ERROR_FILE_NOT_FOUND {
        return Err(PlatformError::OperationFailed(format!(
            "RegDeleteTreeW('{subkey}'): {rc:?}"
        )));
    }
    // SAFETY: Removes the now-empty root key `HKCU\subkey` itself if still present.
    let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())) };
    Ok(())
}

pub(crate) fn open_key_read(subkey: &str) -> Result<Option<OwnedRegKey>, PlatformError> {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Opens `HKCU\subkey` read-only if present.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w.as_ptr()),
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

pub(crate) fn create_key_write(subkey: &str) -> Result<OwnedRegKey, PlatformError> {
    let w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Creates or opens `HKCU\subkey` with `KEY_SET_VALUE`.
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(w.as_ptr()),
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

pub(crate) fn read_string_val(hkey: HKEY, name: &str) -> Result<Option<String>, PlatformError> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: Queries byte length of string value `name_w`.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            None,
            Some(&raw mut len),
        )
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegQueryValueExW('{name}'): {rc:?}"
        )));
    }
    let mut buf = vec![0u8; (len as usize).max(2)];
    // SAFETY: Reads `len` bytes into `buf`.
    let rc2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            Some(buf.as_mut_ptr()),
            Some(&raw mut len),
        )
    };
    if rc2.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegQueryValueExW('{name}') read: {rc2:?}"
        )));
    }
    let u16s: Vec<u16> = buf[..len as usize]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&w| w != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&u16s)))
}

pub(crate) fn read_dword_val(hkey: HKEY, name: &str) -> Result<Option<u32>, PlatformError> {
    let name_w = to_wide(name);
    let mut val = 0u32;
    let mut len = 4u32;
    let mut ty = REG_VALUE_TYPE::default();
    // SAFETY: Queries 4-byte `REG_DWORD` into stack `val`.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            Some((&raw mut val).cast::<u8>()),
            Some(&raw mut len),
        )
    };
    if rc == ERROR_FILE_NOT_FOUND || rc.is_err() || ty != REG_DWORD {
        return Ok(None);
    }
    Ok(Some(val))
}

pub(crate) fn write_string_val(
    hkey: HKEY,
    name: &str,
    val: &str,
    expand: bool,
) -> Result<(), PlatformError> {
    let name_w = to_wide(name);
    let val_w = to_wide(val);
    let bytes =
        // SAFETY: Reinterprets UTF-16 `Vec<u16>` as byte slice for `RegSetValueExW`.
        unsafe { std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2) };
    let ty = if expand { REG_EXPAND_SZ } else { REG_SZ };
    // SAFETY: Writes NUL-terminated UTF-16 string under open `hkey`.
    let rc = unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), ty, Some(bytes)) };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegSetValueExW('{name}'): {rc:?}"
        )));
    }
    Ok(())
}

pub(crate) fn write_dword_val(hkey: HKEY, name: &str, val: u32) -> Result<(), PlatformError> {
    let name_w = to_wide(name);
    let bytes = val.to_le_bytes();
    // SAFETY: Writes 4-byte `REG_DWORD` under open `hkey`.
    let rc = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            Some(0),
            REG_DWORD,
            Some(&bytes),
        )
    };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!(
            "RegSetValueExW('{name}'): {rc:?}"
        )));
    }
    Ok(())
}

pub(crate) fn write_or_delete_str(
    hkey: HKEY,
    name: &str,
    val: Option<&str>,
    expand: bool,
) -> Result<(), PlatformError> {
    if let Some(s) = val {
        write_string_val(hkey, name, s, expand)
    } else {
        let name_w = to_wide(name);
        // SAFETY: Deletes value `name_w` if present; ignores `ERROR_FILE_NOT_FOUND`.
        let rc = unsafe { RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr())) };
        if rc.is_err() && rc != ERROR_FILE_NOT_FOUND {
            return Err(PlatformError::OperationFailed(format!(
                "RegDeleteValueW('{name}'): {rc:?}"
            )));
        }
        Ok(())
    }
}

pub(crate) fn write_or_delete_dword(
    hkey: HKEY,
    name: &str,
    val: Option<u32>,
) -> Result<(), PlatformError> {
    if let Some(v) = val {
        write_dword_val(hkey, name, v)
    } else {
        write_or_delete_str(hkey, name, None, false)
    }
}

pub(crate) fn read_binary_val(hkey: HKEY, name: &str) -> Result<Option<Vec<u8>>, PlatformError> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: Queries byte length of `REG_BINARY` value `name_w`.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            None,
            Some(&raw mut len),
        )
    };
    if rc == ERROR_FILE_NOT_FOUND || rc.is_err() || ty != REG_BINARY || len == 0 {
        return Ok(None);
    }
    let mut buf = vec![0u8; (len as usize).min(4096)];
    let mut out_len = buf.len() as u32;
    // SAFETY: Reads `out_len` binary bytes into `buf`.
    let rc2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&raw mut ty),
            Some(buf.as_mut_ptr()),
            Some(&raw mut out_len),
        )
    };
    if rc2.is_err() {
        return Ok(None);
    }
    buf.truncate(out_len as usize);
    Ok(Some(buf))
}

pub(crate) fn write_or_delete_binary(
    hkey: HKEY,
    name: &str,
    val: Option<&[u8]>,
) -> Result<(), PlatformError> {
    if let Some(bytes) = val {
        let name_w = to_wide(name);
        // SAFETY: Writes `REG_BINARY` payload under open `hkey`.
        let rc = unsafe {
            RegSetValueExW(
                hkey,
                PCWSTR(name_w.as_ptr()),
                Some(0),
                REG_BINARY,
                Some(bytes),
            )
        };
        if rc.is_err() {
            return Err(PlatformError::OperationFailed(format!(
                "RegSetValueExW('{name}'): {rc:?}"
            )));
        }
        Ok(())
    } else {
        write_or_delete_str(hkey, name, None, false)
    }
}
