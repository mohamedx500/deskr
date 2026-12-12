//! `cargo xtask package` — builds portable `.zip`, per-user installer, SBOM, and SHA256SUMS.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail};
use serde_json::Value;

use crate::package_installer::{build_per_user_installer, write_release_manifest_template};

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct PackageOptions {
    out_dir: PathBuf,
    skip_smoke: bool,
    require_msi: bool,
}

/// Builds release `deskr.exe`, portable `.zip`, per-user installer, SBOM, and SHA256SUMS.
pub fn execute(args: &[String]) -> anyhow::Result<()> {
    if !cfg!(windows) {
        bail!("cargo xtask package requires Windows");
    }
    let opts = parse_args(args)?;
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("resolve repo root")?
        .to_path_buf();
    let out_dir = if opts.out_dir.is_absolute() {
        opts.out_dir.clone()
    } else {
        repo_root.join(&opts.out_dir)
    };
    fs::create_dir_all(&out_dir)?;

    let release_exe = build_release_deskr()?;
    let xaml_dll = build_release_xaml_styler(&repo_root)?;
    let shell_menu_dll = build_release_shell_menu(&repo_root)?;
    let stage_dir = stage_portable_tree(&repo_root, &release_exe, &xaml_dll, &shell_menu_dll)?;

    let zip_path = out_dir.join(format!("deskr-{VERSION}-windows-x64-portable.zip"));
    create_portable_zip(&stage_dir, &zip_path)?;
    let installer = build_per_user_installer(
        &repo_root,
        &stage_dir.join(format!("deskr-{VERSION}-portable")),
        &out_dir,
        VERSION,
        opts.require_msi,
    )?;
    let sbom_path = generate_cyclonedx_sbom(&repo_root, &out_dir)?;
    let _ = fs::remove_dir_all(&stage_dir);

    let artifact_paths = [
        zip_path.as_path(),
        installer.path.as_path(),
        sbom_path.as_path(),
    ];
    let sums_path = write_sha256_sums(&out_dir, &artifact_paths)?;
    let manifest_template = write_release_manifest_template(&out_dir, &zip_path, VERSION)?;

    if !opts.skip_smoke {
        smoke_test_portable_zip(&zip_path)?;
        smoke_test_per_user_installer(&installer.path, installer.kind)?;
    }

    println!("=== deskr package Summary ({}) ===", installer.kind);
    for p in [
        zip_path,
        installer.path,
        sbom_path,
        sums_path,
        manifest_template,
    ] {
        let len = fs::metadata(&p)?.len();
        println!("  {} ({len} bytes)", p.display());
    }
    Ok(())
}

fn parse_args(args: &[String]) -> anyhow::Result<PackageOptions> {
    let mut out_dir = PathBuf::from("dist");
    let mut skip_smoke = false;
    let mut require_msi = false;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--out-dir" => {
                let raw = iter.next().context("missing value for --out-dir")?;
                out_dir = PathBuf::from(raw);
            }
            "--skip-smoke" => skip_smoke = true,
            "--require-msi" => require_msi = true,
            other => bail!("unknown package flag '{other}'"),
        }
    }
    Ok(PackageOptions {
        out_dir,
        skip_smoke,
        require_msi,
    })
}

fn build_release_deskr() -> anyhow::Result<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(&cargo)
        .args(["build", "--release", "-p", "deskr", "--locked"])
        .status()
        .context("build release deskr")?;
    anyhow::ensure!(status.success(), "cargo build --release -p deskr failed");
    let target_dir = resolve_target_dir()?;
    let exe = target_dir.join("release").join("deskr.exe");
    anyhow::ensure!(exe.is_file(), "missing release binary {}", exe.display());
    Ok(exe)
}

fn build_release_xaml_styler(repo_root: &Path) -> anyhow::Result<PathBuf> {
    build_release_companion_dll(repo_root, "xaml-styler", "deskr_xaml_styler.dll")
}

fn build_release_shell_menu(repo_root: &Path) -> anyhow::Result<PathBuf> {
    build_release_companion_dll(repo_root, "shell-menu", "deskr_shell_menu.dll")
}

fn build_release_companion_dll(
    repo_root: &Path,
    app_dir: &str,
    dll_name: &str,
) -> anyhow::Result<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let base = repo_root.join("apps").join(app_dir);
    let status = Command::new(&cargo)
        .args(["build", "--release", "--lib", "--manifest-path"])
        .arg(base.join("Cargo.toml"))
        .status()
        .with_context(|| format!("build release {dll_name}"))?;
    anyhow::ensure!(status.success(), "cargo build --release {dll_name} failed");
    let dll = base.join("target").join("release").join(dll_name);
    anyhow::ensure!(dll.is_file(), "missing release DLL {}", dll.display());
    Ok(dll)
}

fn resolve_target_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let out = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()?;
    anyhow::ensure!(out.status.success(), "cargo metadata failed");
    let v: Value = serde_json::from_slice(&out.stdout)?;
    let dir = v
        .get("target_directory")
        .and_then(Value::as_str)
        .context("missing target_directory")?;
    Ok(PathBuf::from(dir))
}

fn stage_portable_tree(
    repo_root: &Path,
    release_exe: &Path,
    xaml_dll: &Path,
    shell_menu_dll: &Path,
) -> anyhow::Result<PathBuf> {
    let stage_root = std::env::temp_dir().join(format!("deskr-pkg-stage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&stage_root);
    let inner = stage_root.join(format!("deskr-{VERSION}-portable"));
    let locales_dir = inner.join("locales");
    fs::create_dir_all(&locales_dir)?;

    fs::copy(release_exe, inner.join("deskr.exe"))?;
    fs::copy(xaml_dll, inner.join("deskr_xaml_styler.dll"))?;
    fs::copy(shell_menu_dll, inner.join("deskr_shell_menu.dll"))?;
    let tauri_center_exe = repo_root
        .join("apps")
        .join("center-ui")
        .join("src-tauri")
        .join("target")
        .join("release")
        .join("deskr-center.exe");
    if tauri_center_exe.is_file() {
        fs::copy(&tauri_center_exe, inner.join("deskr-center.exe"))?;
    }
    fs::write(inner.join("portable.flag"), b"portable\n")?;
    for file in ["LICENSE-MIT", "LICENSE-APACHE", "README.md"] {
        fs::copy(repo_root.join(file), inner.join(file))?;
    }
    for lang in ["en.toml", "ar.toml"] {
        fs::copy(repo_root.join("locales").join(lang), locales_dir.join(lang))?;
    }
    copy_dir_recursive(&repo_root.join("assets"), &inner.join("assets"))?;
    Ok(stage_root)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

fn create_portable_zip(stage_root: &Path, zip_path: &Path) -> anyhow::Result<()> {
    let _ = fs::remove_file(zip_path);
    let folder_name = format!("deskr-{VERSION}-portable");
    let status = Command::new("tar.exe")
        .args(["-a", "-cf"])
        .arg(zip_path)
        .arg(&folder_name)
        .current_dir(stage_root)
        .status()
        .context("invoke tar.exe to build portable zip")?;
    anyhow::ensure!(status.success(), "tar.exe zip failed with {status}");
    Ok(())
}

fn generate_cyclonedx_sbom(repo_root: &Path, out_dir: &Path) -> anyhow::Result<PathBuf> {
    let manifest = repo_root.join("crates").join("app").join("Cargo.toml");
    let generated = repo_root
        .join("crates")
        .join("app")
        .join("deskr_bin.cdx.json");
    let xtask_sbom = repo_root.join("xtask").join("xtask_bin.cdx.json");
    let _ = fs::remove_file(&generated);
    let _ = fs::remove_file(&xtask_sbom);

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(cargo)
        .arg("cyclonedx")
        .arg("--manifest-path")
        .arg(&manifest)
        .args([
            "--describe",
            "binaries",
            "-f",
            "json",
            "--spec-version",
            "1.5",
        ])
        .status()
        .context("invoke cargo cyclonedx")?;
    anyhow::ensure!(status.success(), "cargo cyclonedx failed with {status}");
    anyhow::ensure!(generated.is_file(), "missing SBOM {}", generated.display());

    let dest = out_dir.join(format!("deskr-{VERSION}-sbom.cdx.json"));
    fs::copy(&generated, &dest)?;
    let _ = fs::remove_file(&generated);
    let _ = fs::remove_file(&xtask_sbom);
    Ok(dest)
}

fn write_sha256_sums(out_dir: &Path, artifacts: &[&Path]) -> anyhow::Result<PathBuf> {
    let mut lines = Vec::with_capacity(artifacts.len());
    for path in artifacts {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("invalid artifact filename")?;
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash.ToLowerInvariant()",
                    path.display()
                ),
            ])
            .output()
            .context("compute SHA256 via PowerShell")?;
        anyhow::ensure!(out.status.success(), "Get-FileHash failed for {name}");
        let hash = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        lines.push(format!("{hash}  {name}"));
    }
    let sums_path = out_dir.join("SHA256SUMS.txt");
    fs::write(&sums_path, format!("{}\n", lines.join("\n")))?;
    Ok(sums_path)
}

fn smoke_test_portable_zip(zip_path: &Path) -> anyhow::Result<()> {
    let scratch = std::env::temp_dir().join(format!("deskr-smoke-zip-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch)?;

    let local_app_deskr = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("deskr"));
    let pre_exists = local_app_deskr.as_ref().is_some_and(|p| p.exists());

    let status = Command::new("tar.exe")
        .args(["-xf"])
        .arg(zip_path)
        .current_dir(&scratch)
        .status()?;
    anyhow::ensure!(status.success(), "tar.exe unpack failed");

    let unpacked = scratch.join(format!("deskr-{VERSION}-portable"));
    let exe = unpacked.join("deskr.exe");
    let dry = Command::new(&exe)
        .args(["--host", "--dry-run"])
        .env_remove("DESKR_DATA_DIR")
        .output()?;
    anyhow::ensure!(
        dry.status.success(),
        "portable deskr --host --dry-run failed"
    );
    anyhow::ensure!(
        unpacked.join("data").is_dir(),
        "portable.flag did not create data/"
    );
    for rel in [
        "deskr_xaml_styler.dll",
        "deskr_shell_menu.dll",
        "assets/shell_menu/AppxManifest.xml",
        "assets/shell_styles/profiles.json",
        "assets/THIRD_PARTY_ASSETS.md",
        "assets/cursors/bibata_modern_classic/pack.toml",
    ] {
        anyhow::ensure!(unpacked.join(rel).is_file(), "portable.zip missing {rel}");
    }
    if !pre_exists && let Some(ref p) = local_app_deskr {
        anyhow::ensure!(
            !p.exists(),
            "portable mode unexpectedly created {}",
            p.display()
        );
    }
    let _ = fs::remove_dir_all(&scratch);
    Ok(())
}

fn smoke_test_per_user_installer(installer_path: &Path, kind: &str) -> anyhow::Result<()> {
    if kind != "iexpress-per-user-exe" {
        return Ok(());
    }
    let scratch = std::env::temp_dir().join(format!("deskr-smoke-inst-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    let prefix = scratch.join("prefix");
    let reg_subkey = format!("Software\\deskr_smoke_{}", std::process::id());

    let status = Command::new(installer_path)
        .arg("/Q")
        .env("DESKR_INSTALL_DIR", &prefix)
        .env("DESKR_REG_SUBKEY", &reg_subkey)
        .env("DESKR_SKIP_SHORTCUTS", "1")
        .status()
        .context("run per-user installer smoke test")?;
    anyhow::ensure!(status.success(), "per-user installer exited with {status}");
    anyhow::ensure!(
        prefix.join("deskr.exe").is_file(),
        "missing installed deskr.exe"
    );
    anyhow::ensure!(
        prefix.join("deskr_xaml_styler.dll").is_file(),
        "missing installed deskr_xaml_styler.dll"
    );
    anyhow::ensure!(
        prefix.join("locales").join("ar.toml").is_file(),
        "missing ar.toml"
    );
    anyhow::ensure!(
        prefix
            .join("assets")
            .join("THIRD_PARTY_ASSETS.md")
            .is_file(),
        "per-user installer missing assets/THIRD_PARTY_ASSETS.md"
    );
    anyhow::ensure!(
        prefix.join("uninstall.cmd").is_file(),
        "missing uninstall.cmd"
    );

    let uninst = Command::new("cmd.exe")
        .args(["/c", &prefix.join("uninstall.cmd").to_string_lossy()])
        .status()?;
    anyhow::ensure!(uninst.success(), "uninstall.cmd failed with {uninst}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while prefix.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = fs::remove_dir_all(&scratch);
    Ok(())
}
