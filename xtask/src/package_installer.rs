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
    let status = Command::new("wix")
        .arg("build")
        .arg(&wxs)
        .arg("-d")
        .arg(format!("StageDir={}", stage_dir.display()))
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
    fs::copy(
        stage_dir.join("locales").join("en.toml"),
        payload_dir.join("en.toml"),
    )?;
    fs::copy(
        stage_dir.join("locales").join("ar.toml"),
        payload_dir.join("ar.toml"),
    )?;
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
    fs::write(&sed_path, render_iexpress_sed(&payload_dir, &built_exe))?;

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

fn write_installer_scripts(payload_dir: &Path) -> anyhow::Result<()> {
    let install_cmd = "@echo off\r\npowershell.exe -WindowStyle Hidden -NoProfile -ExecutionPolicy Bypass -File \"%~dp0install.ps1\" %*\r\nexit /b %ERRORLEVEL%\r\n";
    fs::write(payload_dir.join("install.cmd"), install_cmd)?;
    fs::write(payload_dir.join("install.ps1"), INSTALL_PS1)?;
    Ok(())
}

fn render_iexpress_sed(payload_dir: &Path, target_exe: &Path) -> String {
    let src_dir = format!("{}\\", payload_dir.display());
    format!(
        "[Version]\r\n\
         Class=IEXPRESS\r\n\
         SEDVersion=3\r\n\
         [Options]\r\n\
         PackagePurpose=InstallApp\r\n\
         ShowInstallProgramWindow=1\r\n\
         HideExtractAnimation=1\r\n\
         UseLongFileName=1\r\n\
         InsideCompressed=0\r\n\
         CAB_FixedSize=0\r\n\
         CAB_ResvCodeSigning=0\r\n\
         RebootMode=N\r\n\
         InstallPrompt=%InstallPrompt%\r\n\
         DisplayLicense=%DisplayLicense%\r\n\
         FinishMessage=%FinishMessage%\r\n\
         TargetName=%TargetName%\r\n\
         FriendlyName=%FriendlyName%\r\n\
         AppLaunched=%AppLaunched%\r\n\
         PostInstallCmd=%PostInstallCmd%\r\n\
         AdminQuietInstCmd=%AdminQuietInstCmd%\r\n\
         UserQuietInstCmd=%UserQuietInstCmd%\r\n\
         SourceFiles=SourceFiles\r\n\
         [Strings]\r\n\
         InstallPrompt=\r\n\
         DisplayLicense=\r\n\
         FinishMessage=\r\n\
         TargetName={target}\r\n\
         FriendlyName=deskr Per-User Setup\r\n\
         AppLaunched=cmd.exe /c install.cmd --interactive\r\n\
         PostInstallCmd=<None>\r\n\
         AdminQuietInstCmd=cmd.exe /c install.cmd --quiet\r\n\
         UserQuietInstCmd=cmd.exe /c install.cmd --quiet\r\n\
         FILE0=\"deskr.exe\"\r\n\
         FILE1=\"LICENSE-MIT\"\r\n\
         FILE2=\"LICENSE-APACHE\"\r\n\
         FILE3=\"README.md\"\r\n\
         FILE4=\"en.toml\"\r\n\
         FILE5=\"ar.toml\"\r\n\
         FILE6=\"install.cmd\"\r\n\
         FILE7=\"install.ps1\"\r\n\
         FILE8=\"assets.zip\"\r\n\
         [SourceFiles]\r\n\
         SourceFiles0={src_dir}\r\n\
         [SourceFiles0]\r\n\
         %FILE0%=\r\n\
         %FILE1%=\r\n\
         %FILE2%=\r\n\
         %FILE3%=\r\n\
         %FILE4%=\r\n\
         %FILE5%=\r\n\
         %FILE6%=\r\n\
         %FILE7%=\r\n\
         %FILE8%=\r\n",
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
if (-not $skipShortcuts) {
    $sm = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\deskr"
    if (Test-Path $sm) { Remove-Item -Recurse -Force $sm -ErrorAction SilentlyContinue }
    $deskLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "deskr.lnk"
    if (Test-Path $deskLnk) { Remove-Item -Force $deskLnk -ErrorAction SilentlyContinue }
}
Remove-Item -Path ("HKCU:\" + $regSubkey) -Recurse -Force -ErrorAction SilentlyContinue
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
