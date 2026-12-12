//! Per-user non-admin Windows installer builder (WiX MSI, NSIS, or native IExpress EXE).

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

/// Builds a per-user non-admin installer into `out_dir` using WiX, NSIS, or built-in IExpress.
pub fn build_per_user_installer(
    repo_root: &Path,
    stage_dir: &Path,
    out_dir: &Path,
    version: &str,
    require_msi: bool,
) -> anyhow::Result<BuiltInstaller> {
    if command_exists("wix") {
        let msi_path = out_dir.join(format!("deskr-{version}-windows-x64.msi"));
        build_wix_msi(repo_root, stage_dir, &msi_path)?;
        return Ok(BuiltInstaller {
            path: msi_path,
            kind: "wix-msi",
        });
    }
    if require_msi {
        bail!("--require-msi set, but 'wix' CLI was not found on PATH");
    }
    if command_exists("makensis") {
        let exe_path = out_dir.join(format!("deskr-{version}-windows-x64-setup.exe"));
        build_nsis_exe(repo_root, stage_dir, &exe_path)?;
        return Ok(BuiltInstaller {
            path: exe_path,
            kind: "nsis-exe",
        });
    }
    let exe_path = out_dir.join(format!("deskr-{version}-windows-x64-setup.exe"));
    build_iexpress_exe(stage_dir, &exe_path)?;
    Ok(BuiltInstaller {
        path: exe_path,
        kind: "iexpress-per-user-exe",
    })
}

fn command_exists(bin: &str) -> bool {
    Command::new("where.exe")
        .arg(bin)
        .output()
        .is_ok_and(|out| out.status.success())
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

fn build_nsis_exe(repo_root: &Path, stage_dir: &Path, exe_path: &Path) -> anyhow::Result<()> {
    let nsi = repo_root.join("packaging").join("nsis").join("deskr.nsi");
    let status = Command::new("makensis")
        .arg(format!("/DSTAGE_DIR={}", stage_dir.display()))
        .arg(format!("/DOUT_EXE={}", exe_path.display()))
        .arg(&nsi)
        .status()
        .context("invoke makensis")?;
    anyhow::ensure!(status.success(), "makensis failed with status {status}");
    Ok(())
}

fn build_iexpress_exe(stage_dir: &Path, out_exe: &Path) -> anyhow::Result<()> {
    let scratch = std::env::temp_dir().join(format!("deskr-iexpress-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    let payload_dir = scratch.join("payload");
    fs::create_dir_all(&payload_dir)?;

    for file in ["deskr.exe", "LICENSE-MIT", "LICENSE-APACHE", "README.md"] {
        fs::copy(stage_dir.join(file), payload_dir.join(file))?;
    }
    let has_center = copy_optional(stage_dir, &payload_dir, "deskr-center.exe")?;
    let has_xaml = copy_optional(stage_dir, &payload_dir, "deskr_xaml_styler.dll")?;
    let has_shell_menu = copy_optional(stage_dir, &payload_dir, "deskr_shell_menu.dll")?;
    for lang in ["en.toml", "ar.toml"] {
        fs::copy(stage_dir.join("locales").join(lang), payload_dir.join(lang))?;
    }
    let assets_zip = payload_dir.join("assets.zip");
    let zip_status = Command::new("tar.exe")
        .args(["-a", "-cf"])
        .arg(&assets_zip)
        .arg("assets")
        .current_dir(stage_dir)
        .status()
        .context("pack assets.zip for IExpress payload")?;
    anyhow::ensure!(zip_status.success(), "tar.exe assets.zip failed");
    write_installer_scripts(&payload_dir)?;

    let built_exe = scratch.join("deskr-setup.exe");
    let sed_path = scratch.join("deskr.sed");
    fs::write(
        &sed_path,
        render_iexpress_sed(
            &payload_dir,
            &built_exe,
            has_center,
            has_xaml,
            has_shell_menu,
        ),
    )?;
    let status = Command::new("iexpress.exe")
        .args(["/N", "/Q"])
        .arg(&sed_path)
        .current_dir(&scratch)
        .status()
        .context("invoke iexpress.exe")?;
    anyhow::ensure!(status.success(), "iexpress.exe failed with status {status}");
    anyhow::ensure!(
        built_exe.is_file(),
        "iexpress did not produce {}",
        built_exe.display()
    );
    fs::copy(&built_exe, out_exe)?;
    let _ = fs::remove_dir_all(&scratch);
    Ok(())
}

fn copy_optional(stage_dir: &Path, payload_dir: &Path, name: &str) -> anyhow::Result<bool> {
    let src = stage_dir.join(name);
    if src.is_file() {
        fs::copy(&src, payload_dir.join(name))?;
        return Ok(true);
    }
    Ok(false)
}

fn write_installer_scripts(payload_dir: &Path) -> anyhow::Result<()> {
    let install_cmd = "@echo off\r\npowershell.exe -WindowStyle Hidden -NoProfile -ExecutionPolicy Bypass -File \"%~dp0install.ps1\" %*\r\nexit /b %ERRORLEVEL%\r\n";
    fs::write(payload_dir.join("install.cmd"), install_cmd)?;
    fs::write(payload_dir.join("install.ps1"), INSTALL_PS1)?;
    Ok(())
}

fn render_iexpress_sed(
    payload_dir: &Path,
    target_exe: &Path,
    has_center: bool,
    has_xaml: bool,
    has_shell_menu: bool,
) -> String {
    let src_dir = format!("{}\\", payload_dir.display());
    let mut files = vec![
        "deskr.exe",
        "LICENSE-MIT",
        "LICENSE-APACHE",
        "README.md",
        "en.toml",
        "ar.toml",
        "install.cmd",
        "install.ps1",
        "assets.zip",
    ];
    if has_center {
        files.push("deskr-center.exe");
    }
    if has_xaml {
        files.push("deskr_xaml_styler.dll");
    }
    if has_shell_menu {
        files.push("deskr_shell_menu.dll");
    }
    let file_defs: String = files
        .iter()
        .enumerate()
        .map(|(i, f)| format!("FILE{i}=\"{f}\"\r\n"))
        .collect();
    let file_refs: String = (0..files.len())
        .map(|i| format!("%FILE{i}%=\r\n"))
        .collect();
    format!(
        "[Version]\r\nClass=IEXPRESS\r\nSEDVersion=3\r\n\
         [Options]\r\nPackagePurpose=InstallApp\r\nShowInstallProgramWindow=1\r\n\
         HideExtractAnimation=1\r\nUseLongFileName=1\r\nInsideCompressed=0\r\n\
         CAB_FixedSize=0\r\nCAB_ResvCodeSigning=0\r\nRebootMode=N\r\n\
         InstallPrompt=%InstallPrompt%\r\nDisplayLicense=%DisplayLicense%\r\n\
         FinishMessage=%FinishMessage%\r\nTargetName=%TargetName%\r\n\
         FriendlyName=%FriendlyName%\r\nAppLaunched=%AppLaunched%\r\n\
         PostInstallCmd=%PostInstallCmd%\r\nAdminQuietInstCmd=%AdminQuietInstCmd%\r\n\
         UserQuietInstCmd=%UserQuietInstCmd%\r\nSourceFiles=SourceFiles\r\n\
         [Strings]\r\nInstallPrompt=\r\nDisplayLicense=\r\nFinishMessage=\r\n\
         TargetName={target}\r\nFriendlyName=deskr Per-User Setup\r\n\
         AppLaunched=cmd.exe /c install.cmd --interactive\r\nPostInstallCmd=<None>\r\n\
         AdminQuietInstCmd=cmd.exe /c install.cmd --quiet\r\n\
         UserQuietInstCmd=cmd.exe /c install.cmd --quiet\r\n\
         {file_defs}[SourceFiles]\r\nSourceFiles0={src_dir}\r\n[SourceFiles0]\r\n{file_refs}",
        target = target_exe.display(),
        src_dir = src_dir
    )
}

const INSTALL_PS1: &str = r#"$ErrorActionPreference = "Stop"
$src = $PSScriptRoot
$installDir = if ($env:DESKR_INSTALL_DIR) { $env:DESKR_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\deskr" }
$regSubkey = if ($env:DESKR_REG_SUBKEY) { $env:DESKR_REG_SUBKEY } else { "Software\Microsoft\Windows\CurrentVersion\Uninstall\deskr" }
$skipShortcuts = ($env:DESKR_SKIP_SHORTCUTS -eq "1")

New-Item -ItemType Directory -Force -Path $installDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $installDir "locales") | Out-Null

foreach ($f in @("deskr.exe", "LICENSE-MIT", "LICENSE-APACHE", "README.md")) {
    Copy-Item -Force (Join-Path $src $f) (Join-Path $installDir $f)
}
$centerSrc = Join-Path $src "deskr-center.exe"
if (Test-Path $centerSrc) {
    Copy-Item -Force $centerSrc (Join-Path $installDir "deskr-center.exe")
}
$xamlSrc = Join-Path $src "deskr_xaml_styler.dll"
if (Test-Path $xamlSrc) {
    Copy-Item -Force $xamlSrc (Join-Path $installDir "deskr_xaml_styler.dll")
}
$shellMenuSrc = Join-Path $src "deskr_shell_menu.dll"
if (Test-Path $shellMenuSrc) {
    Copy-Item -Force $shellMenuSrc (Join-Path $installDir "deskr_shell_menu.dll")
}
Copy-Item -Force (Join-Path $src "en.toml") (Join-Path $installDir "locales\en.toml")
Copy-Item -Force (Join-Path $src "ar.toml") (Join-Path $installDir "locales\ar.toml")
$assetsZip = Join-Path $src "assets.zip"
if (Test-Path $assetsZip) {
    & tar.exe -xf $assetsZip -C $installDir
}

$uninstallPs1 = @'
$ErrorActionPreference = "Stop"
$installDir = $PSScriptRoot
$regSubkey = "__REG_SUBKEY__"
$skipShortcuts = __SKIP_SHORTCUTS__
$exe = Join-Path $installDir "deskr.exe"
if (Test-Path $exe) {
    & $exe --restore-defaults | Out-Null
    & $exe --shutdown | Out-Null
    $deadline = (Get-Date).AddMilliseconds(2000)
    while ((Get-Date) -lt $deadline) {
        $alive = Get-Process -Name deskr -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
        if (-not $alive) { break }
        Start-Sleep -Milliseconds 100
    }
    $still = Get-Process -Name deskr -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
    if ($still) { $still | Stop-Process -Force -ErrorAction SilentlyContinue }
}
$centerExe = Join-Path $installDir "deskr-center.exe"
if (Test-Path $centerExe) {
    Get-Process -Name deskr-center -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $centerExe } | Stop-Process -Force -ErrorAction SilentlyContinue
}
if (-not $skipShortcuts) {
    $sm = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\deskr"
    if (Test-Path $sm) { Remove-Item -Recurse -Force $sm -ErrorAction SilentlyContinue }
    $deskLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "deskr.lnk"
    if (Test-Path $deskLnk) { Remove-Item -Force $deskLnk -ErrorAction SilentlyContinue }
}
Remove-Item -Path ("HKCU:\" + $regSubkey) -Recurse -Force -ErrorAction SilentlyContinue
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name "Deskr" -ErrorAction SilentlyContinue
Remove-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" -Name "Deskr" -ErrorAction SilentlyContinue
Remove-Item -Path "HKCU:\Software\Classes\DesktopBackground\Shell\Deskr" -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item -Path "HKCU:\Software\deskr\ShellMenu" -Recurse -Force -ErrorAction SilentlyContinue
Get-AppxPackage -Name "Deskr.ShellContextMenu" -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue
$parentDir = Split-Path -Parent $installDir
Set-Location $parentDir
Start-Process -FilePath "cmd.exe" -ArgumentList "/c ping 127.0.0.1 -n 2 >nul & rmdir /s /q `"$installDir`"" -WindowStyle Hidden
'@
$uninstallPs1 = $uninstallPs1.Replace("__REG_SUBKEY__", $regSubkey).Replace("__SKIP_SHORTCUTS__", $(if ($skipShortcuts) { '$true' } else { '$false' }))
Set-Content -Path (Join-Path $installDir "uninstall.ps1") -Value $uninstallPs1 -Encoding UTF8
$uninstallCmd = "@echo off`r`npowershell.exe -NoProfile -ExecutionPolicy Bypass -File `"%~dp0uninstall.ps1`""
Set-Content -Path (Join-Path $installDir "uninstall.cmd") -Value $uninstallCmd -Encoding Ascii

$regFull = "HKCU:\" + $regSubkey
New-Item -Path $regFull -Force | Out-Null
Set-ItemProperty -Path $regFull -Name "DisplayName" -Value "deskr"
Set-ItemProperty -Path $regFull -Name "DisplayVersion" -Value "1.0.0"
Set-ItemProperty -Path $regFull -Name "Publisher" -Value "deskr Contributors"
Set-ItemProperty -Path $regFull -Name "InstallLocation" -Value $installDir
Set-ItemProperty -Path $regFull -Name "UninstallString" -Value ('"' + (Join-Path $installDir "uninstall.cmd") + '"')
Set-ItemProperty -Path $regFull -Name "NoModify" -Value 1 -Type DWord
Set-ItemProperty -Path $regFull -Name "NoRepair" -Value 1 -Type DWord

if (-not $skipShortcuts) {
    $sm = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\deskr"
    New-Item -ItemType Directory -Force -Path $sm | Out-Null
    $ws = New-Object -ComObject WScript.Shell
    foreach ($entry in @(
        @("deskr.lnk", "--center", "Open deskr Control Center and Desktop Host"),
        @("deskr Control Center.lnk", "--center", "Open deskr Control Center"),
        @("deskr Restore Windows Defaults.lnk", "--restore-defaults", "Restore Windows defaults"),
        @("Uninstall deskr.lnk", "", "Uninstall deskr")
    )) {
        $lnk = $ws.CreateShortcut((Join-Path $sm $entry[0]))
        if ($entry[0] -eq "Uninstall deskr.lnk") {
            $lnk.TargetPath = Join-Path $installDir "uninstall.cmd"
        } else {
            $lnk.TargetPath = Join-Path $installDir "deskr.exe"
            $lnk.Arguments = $entry[1]
        }
        $lnk.WorkingDirectory = $installDir
        $lnk.Description = $entry[2]
        $lnk.Save()
    }
    $deskLnk = $ws.CreateShortcut((Join-Path ([Environment]::GetFolderPath("Desktop")) "deskr.lnk"))
    $deskLnk.TargetPath = Join-Path $installDir "deskr.exe"
    $deskLnk.Arguments = "--center"
    $deskLnk.WorkingDirectory = $installDir
    $deskLnk.Description = "Open deskr"
    $deskLnk.Save()
}
if (($args -contains "--interactive") -and (-not $skipShortcuts)) {
    Start-Process -FilePath (Join-Path $installDir "deskr.exe") -ArgumentList "--center" -WorkingDirectory $installDir
}
"#;
