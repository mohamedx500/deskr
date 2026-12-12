//! Per-user Windows autostart manager synchronized with Task Manager -> Startup apps
//! (`HKCU\...\Run` + `Explorer\StartupApproved\Run`, or MSIX `Windows.ApplicationModel.StartupTask`).

use deskr_platform::{AutostartBackend, AutostartManager, AutostartStatus, PlatformError};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE,
    REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::PCWSTR;

const DEFAULT_RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const DEFAULT_APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Canonical display-cased startup entry name shown in Task Manager -> Startup apps.
pub const DEFAULT_AUTOSTART_ENTRY_NAME: &str = "Deskr";
/// 12-byte `StartupApproved\Run` blob marking an entry Enabled in Windows Task Manager.
const STARTUP_APPROVED_ENABLED_BLOB: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Reads and writes per-user Windows startup entries synced with Task Manager and MSIX `StartupTask`.
#[derive(Debug, Clone)]
pub struct WindowsAutostartManager {
    subkey: String,
    approved_subkey: String,
    use_msix_if_packaged: bool,
}

impl Default for WindowsAutostartManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsAutostartManager {
    /// Targets live per-user Windows Startup (`HKCU\...\Run` + `StartupApproved`, or MSIX `StartupTask`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            subkey: DEFAULT_RUN_SUBKEY.to_owned(),
            approved_subkey: DEFAULT_APPROVED_SUBKEY.to_owned(),
            use_msix_if_packaged: true,
        }
    }

    /// Targets isolated `HKCU` test subkeys without touching live Windows Startup or MSIX tasks.
    #[must_use]
    pub fn with_subkey(subkey: impl Into<String>) -> Self {
        let base = subkey.into();
        Self {
            approved_subkey: format!("{base}_approved"),
            subkey: base,
            use_msix_if_packaged: false,
        }
    }

    /// Formats the canonical `--host` command line for `deskr.exe` beside the current executable.
    pub fn current_host_command() -> Result<String, PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::OperationFailed(format!("current_exe failed: {e}")))?;
        let engine_exe = resolve_engine_exe_for_autostart(&exe);
        Ok(format!("\"{}\" --host", engine_exe.display()))
    }

    /// Canonical registry value name (`"Deskr"`).
    #[must_use]
    pub const fn default_entry_name() -> &'static str {
        DEFAULT_AUTOSTART_ENTRY_NAME
    }

    /// Removes isolated test subkeys (`Software\deskr_test_*`), leaving live `Run` untouched.
    pub fn cleanup_test_subkey(&self) {
        if self.subkey.starts_with(r"Software\deskr_test_") {
            for sk in [&self.subkey, &self.approved_subkey] {
                let key_w = to_wide(sk);
                // SAFETY: Deletes only temporary test subkeys prefixed with `Software\deskr_test_`.
                let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(key_w.as_ptr())) };
            }
        }
    }

    /// Writes a raw 12-byte `StartupApproved\Run` binary blob (used by isolated Task Manager tests).
    #[cfg(test)]
    pub(crate) fn write_approved_blob_for_test(
        &self,
        name: &str,
        blob: &[u8],
    ) -> Result<(), PlatformError> {
        write_binary_value(&self.approved_subkey, name, blob)
    }

    fn uses_msix(&self) -> bool {
        self.use_msix_if_packaged && crate::package_identity::is_store_packaged()
    }
}

/// Resolves `deskr.exe` even when invoked from `deskr-center.exe` in the same installation folder.
fn resolve_engine_exe_for_autostart(current_exe: &std::path::Path) -> std::path::PathBuf {
    let is_center = current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("deskr-center.exe"));
    if is_center
        && let Some(dir) = current_exe.parent()
    {
        let sibling = dir.join("deskr.exe");
        if sibling.is_file() {
            return sibling;
        }
        // Development layout: `apps/center-ui/src-tauri/target/<profile>/deskr-center.exe`
        if let Some(root) = dir.ancestors().nth(5) {
            for profile in ["release", "debug"] {
                let cand = root.join("target").join(profile).join("deskr.exe");
                if cand.is_file() {
                    return cand;
                }
            }
        }
    }
    current_exe.to_path_buf()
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
        if self.uses_msix() {
            let st = crate::autostart_msix::query_msix_startup_status()?;
            return Ok(st.enabled.then(|| "msix:DeskrEngineStartupTask".to_owned()));
        }
        read_sz_from_subkey(&self.subkey, name)
    }

    fn write_run_entry(&self, name: &str, command: Option<&str>) -> Result<(), PlatformError> {
        if self.uses_msix() {
            let _ = crate::autostart_msix::set_msix_startup_enabled(command.is_some())?;
            return Ok(());
        }
        match command {
            Some(cmd) => {
                // Delete first so legacy lowercase `"deskr"` rewrites cleanly as `"Deskr"` with zero duplicates.
                let _ = delete_reg_value(&self.subkey, name);
                write_sz_value(&self.subkey, name, cmd)?;
                let _ = delete_reg_value(&self.approved_subkey, name);
                write_binary_value(&self.approved_subkey, name, &STARTUP_APPROVED_ENABLED_BLOB)
            }
            None => {
                delete_reg_value(&self.subkey, name)?;
                delete_reg_value(&self.approved_subkey, name)
            }
        }
    }

    fn query_status(&self, name: &str) -> Result<AutostartStatus, PlatformError> {
        if self.uses_msix() {
            return crate::autostart_msix::query_msix_startup_status();
        }
        let has_run = read_sz_from_subkey(&self.subkey, name)?.is_some();
        if !has_run {
            return Ok(AutostartStatus {
                enabled: false,
                disabled_by_user: false,
                disabled_by_policy: false,
                backend: AutostartBackend::RegistryRun,
            });
        }
        let approved = read_binary_from_subkey(&self.approved_subkey, name)?;
        Ok(classify_startup_approved(approved.as_deref()))
    }

    fn set_enabled(
        &self,
        name: &str,
        enabled: bool,
        command: Option<&str>,
    ) -> Result<AutostartStatus, PlatformError> {
        if self.uses_msix() {
            return crate::autostart_msix::set_msix_startup_enabled(enabled);
        }
        let cmd = if enabled { command } else { None };
        self.write_run_entry(name, cmd)?;
        self.query_status(name)
    }
}

/// Classifies a Windows `Explorer\StartupApproved\Run` binary value (odd byte 0 = disabled).
#[must_use]
pub fn classify_startup_approved(blob: Option<&[u8]>) -> AutostartStatus {
    match blob.and_then(|b| b.first().copied()) {
        Some(flag) if (flag & 0x01) != 0 => AutostartStatus {
            enabled: false,
            disabled_by_user: flag == 0x03,
            disabled_by_policy: flag != 0x03,
            backend: AutostartBackend::RegistryRun,
        },
        _ => AutostartStatus {
            enabled: true,
            disabled_by_user: false,
            disabled_by_policy: false,
            backend: AutostartBackend::RegistryRun,
        },
    }
}

fn open_hkcu_read(subkey: &str) -> Result<Option<OwnedRegKey>, PlatformError> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: `subkey_w` is NUL-terminated UTF-16; `hkey` receives an open read-only key.
    let rc = unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()), Some(0), KEY_QUERY_VALUE, &raw mut hkey)
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegOpenKeyExW('{subkey}'): {rc:?}")));
    }
    Ok(Some(OwnedRegKey(hkey)))
}

fn read_sz_from_subkey(subkey: &str, name: &str) -> Result<Option<String>, PlatformError> {
    let Some(guard) = open_hkcu_read(subkey)? else { return Ok(None) };
    let Some(buf) = read_raw_value(guard.0, name)? else { return Ok(None) };
    let u16s: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&w| w != 0)
        .collect();
    Ok(Some(String::from_utf16_lossy(&u16s)))
}

fn read_binary_from_subkey(subkey: &str, name: &str) -> Result<Option<Vec<u8>>, PlatformError> {
    let Some(guard) = open_hkcu_read(subkey)? else { return Ok(None) };
    read_raw_value(guard.0, name)
}

fn read_raw_value(hkey: HKEY, name: &str) -> Result<Option<Vec<u8>>, PlatformError> {
    let name_w = to_wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut byte_len = 0u32;
    // SAFETY: Queries required buffer byte count for `name_w` under open `hkey`.
    let rc = unsafe {
        RegQueryValueExW(hkey, PCWSTR(name_w.as_ptr()), None, Some(&raw mut ty), None, Some(&raw mut byte_len))
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegQueryValueExW size: {rc:?}")));
    }
    let mut buf = vec![0u8; (byte_len as usize).max(2)];
    // SAFETY: `buf` has `byte_len` bytes allocated for reading the registry value.
    let rc2 = unsafe {
        RegQueryValueExW(hkey, PCWSTR(name_w.as_ptr()), None, Some(&raw mut ty), Some(buf.as_mut_ptr()), Some(&raw mut byte_len))
    };
    if rc2.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegQueryValueExW read: {rc2:?}")));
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
            HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()), Some(0), None,
            REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &raw mut hkey, None,
        )
    };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegCreateKeyExW('{subkey}'): {rc:?}")));
    }
    Ok(OwnedRegKey(hkey))
}

fn write_sz_value(subkey: &str, name: &str, cmd: &str) -> Result<(), PlatformError> {
    let guard = create_hkcu_write(subkey)?;
    let name_w = to_wide(name);
    let cmd_w = to_wide(cmd);
    // SAFETY: `cmd_w` is a live `Vec<u16>` reinterpreted as little-endian UTF-16 bytes.
    let bytes: &[u8] = unsafe { std::slice::from_raw_parts(cmd_w.as_ptr().cast::<u8>(), cmd_w.len() * 2) };
    // SAFETY: `guard.0` is open for `KEY_SET_VALUE` and `bytes` is NUL-terminated UTF-16.
    let rc = unsafe { RegSetValueExW(guard.0, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(bytes)) };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegSetValueExW(REG_SZ): {rc:?}")));
    }
    Ok(())
}

fn write_binary_value(subkey: &str, name: &str, data: &[u8]) -> Result<(), PlatformError> {
    let guard = create_hkcu_write(subkey)?;
    let name_w = to_wide(name);
    // SAFETY: `guard.0` is open for `KEY_SET_VALUE` and `data` is a valid byte slice.
    let rc = unsafe { RegSetValueExW(guard.0, PCWSTR(name_w.as_ptr()), Some(0), REG_BINARY, Some(data)) };
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegSetValueExW(REG_BINARY): {rc:?}")));
    }
    Ok(())
}

fn delete_reg_value(subkey: &str, name: &str) -> Result<(), PlatformError> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    // SAFETY: Opens `HKCU\subkey` for `KEY_SET_VALUE` to delete `name`.
    let rc = unsafe {
        RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(subkey_w.as_ptr()), Some(0), KEY_SET_VALUE, &raw mut hkey)
    };
    if rc == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if rc.is_err() {
        return Err(PlatformError::OperationFailed(format!("RegOpenKeyExW delete: {rc:?}")));
    }
    let guard = OwnedRegKey(hkey);
    let name_w = to_wide(name);
    // SAFETY: `guard.0` is open with `KEY_SET_VALUE` and `name_w` is NUL-terminated UTF-16.
    let del_rc: WIN32_ERROR = unsafe { RegDeleteValueW(guard.0, PCWSTR(name_w.as_ptr())) };
    if del_rc.is_ok() || del_rc == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(PlatformError::OperationFailed(format!("RegDeleteValueW: {del_rc:?}")))
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_registry_autostart_roundtrip_and_task_manager_sync() {
        let test_subkey = format!(r"Software\deskr_test_autostart_{}", std::process::id());
        let mgr = WindowsAutostartManager::with_subkey(&test_subkey);

        assert!(!mgr.query_status("Deskr").expect("empty").enabled);
        let on = mgr.set_enabled("Deskr", true, Some("\"C:\\deskr.exe\" --host")).expect("enable");
        assert!(on.enabled && !on.disabled_by_user);
        assert_eq!(mgr.read_run_entry("deskr").expect("ci read"), Some("\"C:\\deskr.exe\" --host".to_owned()));

        // Simulate Windows Task Manager clicking "Disable" (writes 0x03 to StartupApproved\Run).
        let tm_disabled = [0x03, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        mgr.write_approved_blob_for_test("Deskr", &tm_disabled).expect("tm disable");
        let after_tm = mgr.query_status("Deskr").expect("after tm");
        assert!(!after_tm.enabled && after_tm.disabled_by_user);

        // Re-enabling from Deskr Settings flips Task Manager StartupApproved back to 0x02 (Enabled).
        let re_enabled = mgr.set_enabled("Deskr", true, Some("\"C:\\deskr.exe\" --host")).expect("re-enable");
        assert!(re_enabled.enabled && !re_enabled.disabled_by_user);

        // Disabling from Deskr removes both Run and StartupApproved cleanly.
        let off = mgr.set_enabled("Deskr", false, None).expect("disable");
        assert!(!off.enabled && !off.disabled_by_user);
        assert_eq!(mgr.read_run_entry("Deskr").expect("after delete"), None);
        mgr.cleanup_test_subkey();
    }
}
