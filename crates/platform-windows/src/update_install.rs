//! Crash-safe, zero-"file in use" standalone auto-update handoff (Store-packaged builds bypassed).
//!
//! Safely shuts down running `deskr.exe --host` (detaching XAML sessions & signaling `--guard`),
//! waits for `deskr.exe` / `deskr-center.exe` (and WebView2 children) to exit, handles transiently
//! loaded DLLs via atomic rename-aside (`.old`), preserves all user settings/boxes
//! (`%LOCALAPPDATA%\deskr` and portable `data/`), logs every step to `updater.log`, preserves
//! verified downloads on failure, and relaunches Deskr cleanly only on installer exit code `0`.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use deskr_platform::PlatformError;
use windows::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};

use crate::package_identity::is_store_packaged;

const UPDATE_SCRIPT_TEMPLATE: &str = include_str!("update_handoff.ps1");

/// Kind of cryptographically verified release artifact to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateArtifactKind {
    /// Portable/bundle `.zip` archive applied via atomic swap + rollback.
    ZipArchive,
    /// Per-user `.exe` setup installer executed silently over the current install directory.
    SetupExe,
}

/// Complete plan for applying a verified standalone release update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInstallPlan {
    /// Target release version string (e.g. `"1.1.0"`).
    pub version: String,
    /// Verified local path of the downloaded `.zip` or `.exe` artifact.
    pub artifact_path: PathBuf,
    /// Directory containing `deskr.exe` and companion binaries to update.
    pub install_dir: PathBuf,
    /// Whether this installation is in portable mode (`portable.flag` + `<install_dir>/data/`).
    pub is_portable: bool,
    /// Whether to relaunch `deskr-center.exe` after upgrading.
    pub relaunch_center: bool,
    /// Optional calling process PID (`deskr-center.exe`) to wait on before modifying files.
    pub wait_for_pid: Option<u32>,
    /// Optional temp staging directory under `%TEMP%` to delete ONLY after a successful upgrade.
    pub cleanup_dir: Option<PathBuf>,
    /// Optional explicit updater log path (defaults to `%LOCALAPPDATA%\deskr\logs\updater.log`).
    pub log_path: Option<PathBuf>,
    /// Test-only hook to skip relaunching processes after verifying file swap.
    pub skip_relaunch: bool,
}

/// Resolves the standalone installation directory containing `deskr.exe`.
pub fn resolve_standalone_install_dir() -> Result<PathBuf, PlatformError> {
    if is_store_packaged() {
        return Err(PlatformError::OperationFailed(
            "updates are managed automatically by Microsoft Store".into(),
        ));
    }
    let exe = std::env::current_exe()
        .map_err(|e| PlatformError::OperationFailed(format!("current_exe: {e}")))?;
    let dir = exe
        .parent()
        .ok_or_else(|| PlatformError::OperationFailed("missing executable parent dir".into()))?;
    Ok(dir.to_path_buf())
}

/// Classifies the verified update artifact filename (`.zip` or `.exe` only).
pub fn classify_artifact_kind(path: &Path) -> Result<UpdateArtifactKind, PlatformError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("zip") => Ok(UpdateArtifactKind::ZipArchive),
        Some("exe") => Ok(UpdateArtifactKind::SetupExe),
        _ => Err(PlatformError::OperationFailed(
            "unsupported release artifact extension (expected .zip or .exe)".into(),
        )),
    }
}

/// Derives a safe filename for staging a verified GitHub release download URL.
#[must_use]
pub fn safe_artifact_filename(download_url: &str, version: &str) -> String {
    let raw = download_url.rsplit('/').next().unwrap_or("");
    let clean: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let lower = clean.to_ascii_lowercase();
    if !clean.is_empty() && (lower.ends_with(".zip") || lower.ends_with(".exe")) {
        clean
    } else {
        format!("deskr-{version}-update.zip")
    }
}

/// Resolves Windows PowerShell 5.1 explicitly under `%SystemRoot%` (falling back to `PATH`).
fn resolve_powershell_exe() -> PathBuf {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = PathBuf::from(root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("powershell.exe")
}

/// Writes and spawns the detached updater helper script (refused immediately in Store MSIX builds).
///
/// Uses `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` (NEVER `DETACHED_PROCESS`, which causes
/// Windows PowerShell 5.1 `ConsoleHost` to exit immediately with code 0 without executing `-File`).
pub fn launch_update_handoff(plan: &UpdateInstallPlan) -> Result<PathBuf, PlatformError> {
    if is_store_packaged() {
        return Err(PlatformError::OperationFailed(
            "self-updater is disabled in Microsoft Store builds".into(),
        ));
    }
    if !plan.artifact_path.is_file() {
        return Err(PlatformError::OperationFailed(format!(
            "missing verified update artifact: {}",
            plan.artifact_path.display()
        )));
    }
    let _kind = classify_artifact_kind(&plan.artifact_path)?;
    let script_path = std::env::temp_dir().join(format!(
        "deskr-apply-update-{}-{}.ps1",
        std::process::id(),
        plan.version
            .replace(|c: char| !c.is_ascii_alphanumeric(), "_")
    ));
    let script = render_update_script(plan)?;
    fs::write(&script_path, script.as_bytes())
        .map_err(|e| PlatformError::OperationFailed(format!("write updater script: {e}")))?;

    Command::new(resolve_powershell_exe())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags((CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP).0)
        .spawn()
        .map_err(|e| PlatformError::OperationFailed(format!("spawn updater helper: {e}")))?;
    Ok(script_path)
}

/// Renders the self-cleaning PowerShell updater script handling shutdown, lock-safe swap, logging, and relaunch.
pub fn render_update_script(plan: &UpdateInstallPlan) -> Result<String, PlatformError> {
    let kind = classify_artifact_kind(&plan.artifact_path)?;
    let version = ps_quote(&plan.version);
    let artifact = ps_quote(&plan.artifact_path.to_string_lossy());
    let install_dir = ps_quote(&plan.install_dir.to_string_lossy());
    let cleanup_dir = plan
        .cleanup_dir
        .as_ref()
        .map(|p| ps_quote(&p.to_string_lossy()))
        .unwrap_or_default();
    let log_path = plan
        .log_path
        .as_ref()
        .map(|p| ps_quote(&p.to_string_lossy()))
        .unwrap_or_default();
    let wait_pid = plan.wait_for_pid.unwrap_or(0).to_string();
    let kind_str = match kind {
        UpdateArtifactKind::ZipArchive => "zip",
        UpdateArtifactKind::SetupExe => "exe",
    };
    Ok(UPDATE_SCRIPT_TEMPLATE
        .replace("__VERSION__", &version)
        .replace("__ARTIFACT__", &artifact)
        .replace("__INSTALL_DIR__", &install_dir)
        .replace("__CLEANUP_DIR__", &cleanup_dir)
        .replace("__LOG_PATH__", &log_path)
        .replace("__WAIT_PID__", &wait_pid)
        .replace("__KIND__", kind_str)
        .replace("__IS_PORTABLE__", ps_bool(plan.is_portable))
        .replace("__RELAUNCH_CENTER__", ps_bool(plan.relaunch_center))
        .replace("__SKIP_RELAUNCH__", ps_bool(plan.skip_relaunch)))
}

fn ps_bool(v: bool) -> &'static str {
    if v { "$true" } else { "$false" }
}

fn ps_quote(raw: &str) -> String {
    raw.replace('\'', "''")
}
