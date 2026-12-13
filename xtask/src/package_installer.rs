//! Per-user non-admin Windows installer builder (NSIS MUI2 interactive wizard or WiX MSI).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};

/// Result of building the per-user installer artifact.
pub struct BuiltInstaller {
    pub path: PathBuf,
    pub kind: &'static str,
}

/// Writes `release-manifest.template.toml` pre-populated with exact version, URL, and ZIP SHA-256.
pub fn write_release_manifest_template(
    out_dir: &Path,
    zip_path: &Path,
    version: &str,
) -> anyhow::Result<PathBuf> {
    let name = zip_path
        .file_name()
        .and_then(|n| n.to_str())
        .context("invalid zip filename")?;
    let out = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash.ToLowerInvariant()",
                zip_path.display()
            ),
        ])
        .output()
        .context("compute release manifest SHA256")?;
    anyhow::ensure!(out.status.success(), "Get-FileHash failed for {name}");
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let tmpl = format!(
        "# Signed GitHub Release manifest template for standalone auto-updater.\n\
         # Sign the canonical payload with your ECDSA NIST P-256 private key (raw 64-byte r||s hex):\n\
         #   deskr-release-v1\\n{version}\\nv{version}\\nhttps://github.com/mohamedx500/deskr/releases/download/v{version}/{name}\\n{sha}\\n\n\
         schema_version = 1\n\
         version = \"{version}\"\n\
         tag = \"v{version}\"\n\
         download_url = \"https://github.com/mohamedx500/deskr/releases/download/v{version}/{name}\"\n\
         sha256 = \"{sha}\"\n\
         signature_p256 = \"REPLACE_WITH_128_HEX_ECDSA_P256_SIGNATURE\"\n\
         notes = \"Deskr v{version} release.\"\n"
    );
    let path = out_dir.join("release-manifest.template.toml");
    fs::write(&path, tmpl)?;
    Ok(path)
}

/// Builds a per-user non-admin installer into `out_dir` (WiX MSI if `--require-msi`, else NSIS MUI2 `.exe`).
pub fn build_per_user_installer(
    repo_root: &Path,
    stage_dir: &Path,
    out_dir: &Path,
    version: &str,
    require_msi: bool,
) -> anyhow::Result<BuiltInstaller> {
    if require_msi {
        if !command_exists("wix") {
            bail!("--require-msi set, but 'wix' CLI was not found on PATH");
        }
        let msi_path = out_dir.join(format!("deskr-{version}-windows-x64.msi"));
        build_wix_msi(repo_root, stage_dir, &msi_path)?;
        return Ok(BuiltInstaller {
            path: msi_path,
            kind: "wix-msi",
        });
    }
    let Some(makensis) = find_makensis() else {
        bail!(
            "NSIS compiler 'makensis.exe' was not found on PATH or standard install locations \
             (%LOCALAPPDATA%\\Programs\\NSIS, Program Files\\NSIS). Install NSIS 3.x to build the \
             interactive Windows setup wizard."
        );
    };
    let exe_path = out_dir.join(format!("deskr-{version}-windows-x64-setup.exe"));
    build_nsis_exe(&makensis, repo_root, stage_dir, &exe_path, version)?;
    Ok(BuiltInstaller {
        path: exe_path,
        kind: "nsis-mui2-exe",
    })
}

fn command_exists(bin: &str) -> bool {
    Command::new("where.exe")
        .arg(bin)
        .output()
        .is_ok_and(|out| out.status.success())
}

fn find_makensis() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where.exe").arg("makensis.exe").output()
        && out.status.success()
    {
        let first = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        if !first.is_empty() && Path::new(&first).is_file() {
            return Some(PathBuf::from(first));
        }
    }
    let mut candidates = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local).join("Programs\\NSIS\\makensis.exe"));
    }
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(PathBuf::from(pf86).join("NSIS\\makensis.exe"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("NSIS\\makensis.exe"));
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn build_wix_msi(repo_root: &Path, stage_dir: &Path, msi_path: &Path) -> anyhow::Result<()> {
    let wxs = repo_root.join("packaging").join("wix").join("deskr.wxs");
    let has_center = if stage_dir.join("deskr-center.exe").is_file() {
        "1"
    } else {
        "0"
    };
    let has_xaml = if stage_dir.join("deskr_xaml_styler.dll").is_file() {
        "1"
    } else {
        "0"
    };
    let status = Command::new("wix")
        .arg("build")
        .arg(&wxs)
        .arg("-d")
        .arg(format!("StageDir={}", stage_dir.display()))
        .arg("-d")
        .arg(format!("HasCenterUi={has_center}"))
        .arg("-d")
        .arg(format!("HasXamlStyler={has_xaml}"))
        .arg("-o")
        .arg(msi_path)
        .status()
        .context("invoke wix build")?;
    anyhow::ensure!(status.success(), "wix build failed with status {status}");
    Ok(())
}

fn build_nsis_exe(
    makensis: &Path,
    repo_root: &Path,
    stage_dir: &Path,
    exe_path: &Path,
    version: &str,
) -> anyhow::Result<()> {
    let nsi = repo_root.join("packaging").join("nsis").join("deskr.nsi");
    let icon = repo_root
        .join("assets")
        .join("shell_menu")
        .join("deskr.ico");
    let mut cmd = Command::new(makensis);
    cmd.arg("/V2")
        .arg(format!("/DSTAGE_DIR={}", stage_dir.display()))
        .arg(format!("/DOUT_EXE={}", exe_path.display()))
        .arg(format!("/DAPP_VERSION={version}"));
    if icon.is_file() {
        cmd.arg(format!("/DICON_PATH={}", icon.display()));
    }
    let status = cmd.arg(&nsi).status().context("invoke makensis.exe")?;
    anyhow::ensure!(status.success(), "makensis.exe failed with status {status}");
    anyhow::ensure!(
        exe_path.is_file(),
        "makensis.exe did not produce {}",
        exe_path.display()
    );
    Ok(())
}
