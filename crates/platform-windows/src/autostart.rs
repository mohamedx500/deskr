//! Per-user Windows autostart manager synchronized with Task Manager -> Startup apps
//! (`HKCU\...\Run` + `Explorer\StartupApproved\Run`, or MSIX `Windows.ApplicationModel.StartupTask`).

use deskr_platform::{AutostartBackend, AutostartManager, AutostartStatus, PlatformError};

use crate::autostart_reg::{
    delete_hkcu_key, delete_reg_value, read_binary_from_subkey, read_sz_from_subkey,
    write_binary_value, write_sz_value,
};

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
                delete_hkcu_key(sk);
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
    if is_center && let Some(dir) = current_exe.parent() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_registry_autostart_roundtrip_and_task_manager_sync() {
        let test_subkey = format!(r"Software\deskr_test_autostart_{}", std::process::id());
        let mgr = WindowsAutostartManager::with_subkey(&test_subkey);

        assert!(!mgr.query_status("Deskr").expect("empty").enabled);
        let on = mgr
            .set_enabled("Deskr", true, Some("\"C:\\deskr.exe\" --host"))
            .expect("enable");
        assert!(on.enabled && !on.disabled_by_user);
        assert_eq!(
            mgr.read_run_entry("deskr").expect("ci read"),
            Some("\"C:\\deskr.exe\" --host".to_owned())
        );

        // Simulate Windows Task Manager clicking "Disable" (writes 0x03 to StartupApproved\Run).
        let tm_disabled = [0x03, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8];
        mgr.write_approved_blob_for_test("Deskr", &tm_disabled)
            .expect("tm disable");
        let after_tm = mgr.query_status("Deskr").expect("after tm");
        assert!(!after_tm.enabled && after_tm.disabled_by_user);

        // Re-enabling from Deskr Settings flips Task Manager StartupApproved back to 0x02 (Enabled).
        let re_enabled = mgr
            .set_enabled("Deskr", true, Some("\"C:\\deskr.exe\" --host"))
            .expect("re-enable");
        assert!(re_enabled.enabled && !re_enabled.disabled_by_user);

        // Disabling from Deskr removes both Run and StartupApproved cleanly.
        let off = mgr.set_enabled("Deskr", false, None).expect("disable");
        assert!(!off.enabled && !off.disabled_by_user);
        assert_eq!(mgr.read_run_entry("Deskr").expect("after delete"), None);
        mgr.cleanup_test_subkey();
    }
}
