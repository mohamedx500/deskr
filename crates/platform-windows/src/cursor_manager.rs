//! Per-user Windows cursor manager (`HKCU\Control Panel\Cursors` + `SPI_SETCURSORS`) (`M2.3`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use deskr_core::{CursorRasterJobSpec, CursorRole, CursorSnapshot, validate_cursor_bytes};
use deskr_platform::{CursorManager, PlatformError};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyCursor, GetForegroundWindow, GetWindowThreadProcessId, LoadCursorFromFileW,
    SPI_SETCURSORS, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{PCWSTR, PWSTR};

use crate::reg_hkcu::{
    create_key_write, delete_test_subkey, open_key_read, read_dword_val, read_string_val, to_wide,
    write_dword_val, write_or_delete_dword, write_or_delete_str, write_string_val,
};

const DEFAULT_CURSORS_SUBKEY: &str = r"Control Panel\Cursors";
static WORKER_JOB_SEQ: AtomicU64 = AtomicU64::new(1);

/// Per-user Windows cursor scheme manager with strict pre-apply validation and test subkey isolation.
#[derive(Debug, Clone)]
pub struct WindowsCursorManager {
    subkey: String,
    broadcast_spi: bool,
}

impl Default for WindowsCursorManager {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsCursorManager {
    /// Targets standard `HKCU\Control Panel\Cursors` and broadcasts `SPI_SETCURSORS`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            subkey: DEFAULT_CURSORS_SUBKEY.to_owned(),
            broadcast_spi: true,
        }
    }

    /// Targets an isolated `HKCU` test subkey without mutating live OS cursors (`RSK-06`).
    #[must_use]
    pub fn with_test_subkey(subkey: impl Into<String>) -> Self {
        Self {
            subkey: subkey.into(),
            broadcast_spi: false,
        }
    }

    /// Deletes a temporary `Software\deskr_test_cursors_*` registry subkey after tests.
    pub fn cleanup_test_subkey(&self) {
        delete_test_subkey(&self.subkey);
    }

    fn notify_system_cursors(&self) -> Result<(), PlatformError> {
        if !self.broadcast_spi {
            return Ok(());
        }
        // SAFETY: `SPI_SETCURSORS` reloads `HKCU\Control Panel\Cursors` without pointer buffer args.
        // Windows 11 rejects `SPIF_UPDATEINIFILE | SPIF_SENDCHANGE` on `SPI_SETCURSORS`; `0` reloads immediately.
        unsafe {
            SystemParametersInfoW(
                SPI_SETCURSORS,
                0,
                None,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        }
        .map_err(|e| PlatformError::OperationFailed(format!("SPI_SETCURSORS failed: {e}")))
    }
}

impl CursorManager for WindowsCursorManager {
    fn capture_snapshot(&self) -> Result<CursorSnapshot, PlatformError> {
        let Some(key) = open_key_read(&self.subkey)? else {
            let mut role_paths = BTreeMap::new();
            for role in CursorRole::ALL {
                role_paths.insert(role.reg_value_name().to_owned(), None);
            }
            return Ok(CursorSnapshot {
                role_paths,
                ..CursorSnapshot::default()
            });
        };
        let scheme_name = read_string_val(key.0, "")?;
        let scheme_source = read_dword_val(key.0, "Scheme Source")?;
        let cursor_base_size = read_dword_val(key.0, "CursorBaseSize")?;
        let mut role_paths = BTreeMap::new();
        for role in CursorRole::ALL {
            let name = role.reg_value_name();
            role_paths.insert(name.to_owned(), read_string_val(key.0, name)?);
        }
        Ok(CursorSnapshot {
            scheme_name,
            scheme_source,
            cursor_base_size,
            role_paths,
            modified_by_deskr: false,
        })
    }

    fn apply_scheme(
        &mut self,
        scheme_label: &str,
        size_px: u16,
        role_files: &BTreeMap<CursorRole, PathBuf>,
    ) -> Result<(), PlatformError> {
        for path in role_files.values() {
            verify_loadable_cursor_file(path)?;
        }
        let key = create_key_write(&self.subkey)?;
        write_string_val(key.0, "", scheme_label, false)?;
        write_dword_val(key.0, "Scheme Source", 1)?;
        write_dword_val(key.0, "CursorBaseSize", u32::from(size_px.clamp(24, 128)))?;
        for (role, path) in role_files {
            write_string_val(key.0, role.reg_value_name(), &path.to_string_lossy(), true)?;
        }
        drop(key);
        self.notify_system_cursors()
    }

    fn restore_snapshot(&mut self, snapshot: &CursorSnapshot) -> Result<(), PlatformError> {
        let key = create_key_write(&self.subkey)?;
        write_or_delete_str(key.0, "", snapshot.scheme_name.as_deref(), false)?;
        write_or_delete_dword(key.0, "Scheme Source", snapshot.scheme_source)?;
        write_or_delete_dword(key.0, "CursorBaseSize", snapshot.cursor_base_size)?;
        for role in CursorRole::ALL {
            let reg_name = role.reg_value_name();
            let orig = snapshot
                .role_paths
                .get(reg_name)
                .and_then(|opt| opt.as_deref());
            write_or_delete_str(key.0, reg_name, orig, true)?;
        }
        drop(key);
        self.notify_system_cursors()
    }

    fn run_svg_raster_job(&self, spec: &CursorRasterJobSpec) -> Result<(), PlatformError> {
        let exe = std::env::current_exe()
            .map_err(|e| PlatformError::OperationFailed(format!("current_exe: {e}")))?;
        let seq = WORKER_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
        let manifest_path = std::env::temp_dir().join(format!(
            "deskr_cursor_svg_{}_{seq}.json",
            std::process::id()
        ));
        let payload = spec
            .to_json_string()
            .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
        fs::write(&manifest_path, payload.as_bytes())
            .map_err(|e| PlatformError::OperationFailed(format!("write cursor job: {e}")))?;
        let job_arg = format!("cursor-svg:{}", manifest_path.display());
        let child = crate::desktop_attach::spawn_on_default_desktop(
            &exe,
            &["--worker", "--job", &job_arg],
        );
        let res = match child {
            Ok(c) => match c.wait_timeout(8_000) {
                Ok(Some(0)) => Ok(()),
                Ok(Some(code)) => Err(PlatformError::OperationFailed(format!(
                    "cursor-svg worker exited with status {code}"
                ))),
                Ok(None) => {
                    let _ = c.terminate(1);
                    Err(PlatformError::OperationFailed(
                        "cursor-svg worker timed out after 8000ms".into(),
                    ))
                }
                Err(e) => Err(e),
            },
            Err(e) => Err(PlatformError::OperationFailed(format!(
                "spawn cursor-svg worker failed: {e}"
            ))),
        };
        let _ = fs::remove_file(&manifest_path);
        res
    }

    fn foreground_process_name(&self) -> Option<String> {
        query_foreground_process_basename()
    }
}

struct OwnedProcHandle(HANDLE);
impl Drop for OwnedProcHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closes owned `OpenProcess` handle once on scope exit.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

fn query_foreground_process_basename() -> Option<String> {
    // SAFETY: Queries current foreground `HWND` without mutating focus.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: `pid` is a valid stack `u32` receiving the owning process ID.
    let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
    if pid == 0 {
        return None;
    }
    // SAFETY: Opens target process strictly for `PROCESS_QUERY_LIMITED_INFORMATION`.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let handle = OwnedProcHandle(raw);
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` has capacity `len` UTF-16 code units for `QueryFullProcessImageNameW`.
    unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &raw mut len,
        )
    }
    .ok()?;
    let full = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&full)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
}

fn verify_loadable_cursor_file(path: &Path) -> Result<(), PlatformError> {
    let bytes = fs::read(path).map_err(|e| {
        PlatformError::OperationFailed(format!("unreadable cursor '{}': {e}", path.display()))
    })?;
    validate_cursor_bytes(&bytes).map_err(|e| {
        PlatformError::OperationFailed(format!("invalid cursor '{}': {e}", path.display()))
    })?;
    let path_w = to_wide(&path.to_string_lossy());
    // SAFETY: `path_w` is NUL-terminated UTF-16; verifies Win32 can load a non-null `HCURSOR`.
    let hcur = unsafe { LoadCursorFromFileW(PCWSTR(path_w.as_ptr())) }.map_err(|e| {
        PlatformError::OperationFailed(format!("LoadCursorFromFileW('{}'): {e}", path.display()))
    })?;
    if hcur.is_invalid() {
        return Err(PlatformError::OperationFailed(format!(
            "LoadCursorFromFileW returned null for '{}'",
            path.display()
        )));
    }
    // SAFETY: `hcur` was freshly loaded via `LoadCursorFromFileW` and is not shared.
    let _ = unsafe { DestroyCursor(hcur) };
    Ok(())
}
