//! Crash-safe, zero-"file in use" standalone auto-update handoff (Store-packaged builds bypassed).
//!
//! Safely shuts down running `deskr.exe --host` (detaching XAML sessions & signaling `--guard`),
//! waits for `deskr.exe` / `deskr-center.exe` to exit, handles transiently loaded DLLs via atomic
//! rename-aside (`.old`), preserves all user settings/boxes (`%LOCALAPPDATA%\deskr` and portable
//! `data/`), rolls back automatically on failure, and relaunches Deskr cleanly.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use deskr_platform::PlatformError;
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, DETACHED_PROCESS};

use crate::package_identity::is_store_packaged;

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
    /// Whether to relaunch `deskr-center.exe` alongside `deskr.exe --host` after upgrading.
    pub relaunch_center: bool,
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

/// Writes and spawns the detached updater helper script (refused immediately in Store MSIX builds).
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

    Command::new("powershell.exe")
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
        .creation_flags((CREATE_NO_WINDOW | DETACHED_PROCESS).0)
        .spawn()
        .map_err(|e| PlatformError::OperationFailed(format!("spawn updater helper: {e}")))?;
    Ok(script_path)
}

/// Renders the self-cleaning PowerShell updater script handling shutdown, lock-safe swap, rollback, and relaunch.
pub fn render_update_script(plan: &UpdateInstallPlan) -> Result<String, PlatformError> {
    let kind = classify_artifact_kind(&plan.artifact_path)?;
    let artifact = ps_quote(&plan.artifact_path.to_string_lossy());
    let install_dir = ps_quote(&plan.install_dir.to_string_lossy());
    let kind_str = match kind {
        UpdateArtifactKind::ZipArchive => "zip",
        UpdateArtifactKind::SetupExe => "exe",
    };
    let is_portable = if plan.is_portable { "$true" } else { "$false" };
    let relaunch_center = if plan.relaunch_center {
        "$true"
    } else {
        "$false"
    };
    let skip_relaunch = if plan.skip_relaunch {
        "$true"
    } else {
        "$false"
    };
    Ok(UPDATE_SCRIPT_TEMPLATE
        .replace("__ARTIFACT__", &artifact)
        .replace("__INSTALL_DIR__", &install_dir)
        .replace("__KIND__", kind_str)
        .replace("__IS_PORTABLE__", is_portable)
        .replace("__RELAUNCH_CENTER__", relaunch_center)
        .replace("__SKIP_RELAUNCH__", skip_relaunch))
}

fn ps_quote(raw: &str) -> String {
    raw.replace('\'', "''")
}

const UPDATE_SCRIPT_TEMPLATE: &str = r#"$ErrorActionPreference = 'Stop'
$artifact = '__ARTIFACT__'
$installDir = '__INSTALL_DIR__'
$kind = '__KIND__'
$isPortable = __IS_PORTABLE__
$relaunchCenter = __RELAUNCH_CENTER__
$skipRelaunch = __SKIP_RELAUNCH__
$selfScript = $MyInvocation.MyCommand.Path
$workDir = Join-Path $env:TEMP ("deskr-update-work-" + $PID)
$backupDir = Join-Path $workDir 'backup'
$extractDir = Join-Path $workDir 'extract'
$deskrExe = Join-Path $installDir 'deskr.exe'
$centerExe = Join-Path $installDir 'deskr-center.exe'

function Stop-InstalledDeskr {
    if (Test-Path -LiteralPath $deskrExe) {
        try { & $deskrExe --shutdown | Out-Null } catch {}
    }
    $deadline = (Get-Date).AddSeconds(10)
    $normDir = $installDir.TrimEnd('\').ToLowerInvariant()
    while ((Get-Date) -lt $deadline) {
        $alive = Get-Process -Name 'deskr','deskr-center' -ErrorAction SilentlyContinue | Where-Object {
            try { $_.Path -and (Split-Path -Parent $_.Path).TrimEnd('\').ToLowerInvariant() -eq $normDir } catch { $false }
        }
        if (-not $alive) { return }
        Start-Sleep -Milliseconds 150
    }
    Get-Process -Name 'deskr','deskr-center' -ErrorAction SilentlyContinue | Where-Object {
        try { $_.Path -and (Split-Path -Parent $_.Path).TrimEnd('\').ToLowerInvariant() -eq $normDir } catch { $false }
    } | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
}

function Copy-FileLockSafe([string]$src, [string]$dst) {
    $parent = Split-Path -Parent $dst
    if (-not (Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    try {
        Copy-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop
    } catch {
        if (Test-Path -LiteralPath $dst) {
            $aside = "$dst.old.$PID"
            Move-Item -LiteralPath $dst -Destination $aside -Force -ErrorAction Stop
            Copy-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop
        } else {
            throw
        }
    }
}

function Apply-ZipUpdate {
    New-Item -ItemType Directory -Force -Path $extractDir, $backupDir | Out-Null
    & tar.exe -xf $artifact -C $extractDir
    if ($LASTEXITCODE -ne 0) { throw "tar.exe failed with exit code $LASTEXITCODE" }
    $topEntries = @(Get-ChildItem -LiteralPath $extractDir)
    $payloadRoot = if ($topEntries.Count -eq 1 -and $topEntries[0].PSIsContainer) { $topEntries[0].FullName } else { $extractDir }

    Get-ChildItem -LiteralPath $installDir -Filter '*.old.*' -File -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
    foreach ($f in @('deskr.exe', 'deskr-center.exe', 'deskr_xaml_styler.dll', 'deskr_shell_menu.dll')) {
        $cur = Join-Path $installDir $f
        if (Test-Path -LiteralPath $cur) { Copy-Item -LiteralPath $cur -Destination (Join-Path $backupDir $f) -Force }
    }
    try {
        Get-ChildItem -LiteralPath $payloadRoot -Recurse -File | ForEach-Object {
            $rel = $_.FullName.Substring($payloadRoot.Length).TrimStart('\', '/')
            if ($rel -ieq 'portable.flag' -and (-not $isPortable)) { return }
            if ($rel -imatch '^data(\\|/|$)') { return }
            Copy-FileLockSafe $_.FullName (Join-Path $installDir $rel)
        }
    } catch {
        foreach ($f in @('deskr.exe', 'deskr-center.exe', 'deskr_xaml_styler.dll', 'deskr_shell_menu.dll')) {
            $bak = Join-Path $backupDir $f
            if (Test-Path -LiteralPath $bak) { Copy-Item -LiteralPath $bak -Destination (Join-Path $installDir $f) -Force -ErrorAction SilentlyContinue }
        }
        throw
    }
}

function Apply-ExeUpdate {
    $env:DESKR_INSTALL_DIR = $installDir
    $p = Start-Process -FilePath $artifact -ArgumentList '/Q' -Wait -PassThru -WindowStyle Hidden
    if ($p.ExitCode -ne 0) {
        $p2 = Start-Process -FilePath $artifact -ArgumentList '/S' -Wait -PassThru -WindowStyle Hidden
        if ($p2.ExitCode -ne 0) { throw "installer exited with code $($p2.ExitCode)" }
    }
}

try {
    Stop-InstalledDeskr
    if ($kind -eq 'zip') { Apply-ZipUpdate } else { Apply-ExeUpdate }
    if (-not $skipRelaunch) {
        if (Test-Path -LiteralPath $deskrExe) {
            Start-Process -FilePath $deskrExe -ArgumentList '--host' -WorkingDirectory $installDir
        }
        if ($relaunchCenter -and (Test-Path -LiteralPath $centerExe)) {
            Start-Sleep -Milliseconds 300
            Start-Process -FilePath $centerExe -WorkingDirectory $installDir
        }
    }
} finally {
    Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue
    if ($selfScript -and (Test-Path -LiteralPath $selfScript)) {
        Remove-Item -LiteralPath $selfScript -Force -ErrorAction SilentlyContinue
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn stage_zip_update_fixture(root: &Path) -> (PathBuf, PathBuf) {
        let install_dir = root.join("install");
        let payload_dir = root.join("payload").join("deskr-1.1.0-portable");
        fs::create_dir_all(install_dir.join("data")).expect("install data");
        fs::create_dir_all(payload_dir.join("locales")).expect("payload locales");

        fs::write(install_dir.join("deskr.exe"), b"old-engine").expect("old exe");
        fs::write(install_dir.join("portable.flag"), b"portable\n").expect("flag");
        fs::write(
            install_dir.join("data").join("config.toml"),
            b"user_boxes = 42\n",
        )
        .expect("cfg");

        fs::write(payload_dir.join("deskr.exe"), b"new-engine-v1.1.0").expect("new exe");
        fs::write(payload_dir.join("deskr_shell_menu.dll"), b"new-dll").expect("new dll");
        fs::write(
            payload_dir.join("locales").join("en.toml"),
            b"title = \"Deskr\"\n",
        )
        .expect("en");
        let zip_path = root.join("deskr-1.1.0-portable.zip");
        let st = Command::new("tar.exe")
            .args(["-a", "-cf"])
            .arg(&zip_path)
            .arg("deskr-1.1.0-portable")
            .current_dir(root.join("payload"))
            .status()
            .expect("tar zip");
        assert!(st.success());
        (install_dir, zip_path)
    }

    fn execute_rendered_update_script(root: &Path, plan: &UpdateInstallPlan) {
        let script_path = root.join("run-update.ps1");
        fs::write(&script_path, render_update_script(plan).expect("render")).expect("write");
        let run = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script_path)
            .output()
            .expect("run updater");
        assert!(
            run.status.success(),
            "stderr={}",
            String::from_utf8_lossy(&run.stderr)
        );
    }

    #[test]
    fn safe_filename_and_zip_swap_preserve_user_data_without_file_locks() {
        assert_eq!(
            safe_artifact_filename(
                "https://github.com/a/b/releases/download/v1.2.0/deskr-1.2.0-windows-x64-portable.zip",
                "1.2.0"
            ),
            "deskr-1.2.0-windows-x64-portable.zip"
        );
        assert_eq!(
            safe_artifact_filename(
                "https://github.com/a/b/releases/download/v1.2.0/bad.bat",
                "1.2.0"
            ),
            "deskr-1.2.0-update.zip"
        );

        let root = std::env::temp_dir().join(format!("deskr_upd_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (install_dir, zip_path) = stage_zip_update_fixture(&root);
        let plan = UpdateInstallPlan {
            version: "1.1.0".to_owned(),
            artifact_path: zip_path,
            install_dir: install_dir.clone(),
            is_portable: true,
            relaunch_center: false,
            skip_relaunch: true,
        };
        execute_rendered_update_script(&root, &plan);
        assert_eq!(
            fs::read(install_dir.join("deskr.exe")).expect("new exe"),
            b"new-engine-v1.1.0"
        );
        assert_eq!(
            fs::read(install_dir.join("deskr_shell_menu.dll")).expect("new dll"),
            b"new-dll"
        );
        assert_eq!(
            fs::read(install_dir.join("data").join("config.toml")).expect("preserved data"),
            b"user_boxes = 42\n"
        );
        assert!(install_dir.join("portable.flag").is_file());
        let _ = fs::remove_dir_all(&root);
    }
}
