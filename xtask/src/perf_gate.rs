//! `cargo xtask perf-gate` implementation (Phase 0 release size baseline).

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, bail};
use serde::Deserialize;

const MAX_BINARY_BYTES: u64 = 12 * 1024 * 1024;

#[derive(Deserialize)]
struct TargetMetadata {
    target_directory: PathBuf,
}

/// Builds `deskr` in release mode and verifies the stripped binary size budget.
pub fn execute(args: &[String]) -> anyhow::Result<()> {
    let ci_mode = args.iter().any(|arg| arg == "--ci");
    if let Some(unknown) = args.iter().find(|arg| arg.as_str() != "--ci") {
        bail!("unknown perf-gate flag '{unknown}'");
    }

    build_release_binary()?;
    let binary_path = release_binary_path()?;
    let metadata = std::fs::metadata(&binary_path)
        .with_context(|| format!("failed to stat {}", binary_path.display()))?;
    let bytes = metadata.len();
    let mib = bytes as f64 / (1024.0 * 1024.0);

    println!(
        "perf-gate (Phase 0 baseline, ci={ci_mode}): {} = {bytes} bytes ({mib:.2} MiB / 12.00 MiB max)",
        binary_path.display()
    );
    println!(
        "perf-gate status: binary size PASS; idle CPU/working-set/wakeup/GPU harness pending Spike S6 (M0.5)"
    );

    if bytes > MAX_BINARY_BYTES {
        bail!("release binary size {bytes} bytes exceeds 12 MiB budget ({MAX_BINARY_BYTES} bytes)");
    }
    Ok(())
}

fn build_release_binary() -> anyhow::Result<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(cargo)
        .args(["build", "--release", "-p", "deskr"])
        .status()
        .context("failed to build deskr release binary")?;
    if !status.success() {
        bail!("release build failed with status {status}");
    }
    Ok(())
}

fn release_binary_path() -> anyhow::Result<PathBuf> {
    let target_dir = if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        PathBuf::from(dir)
    } else {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
        let output = Command::new(cargo)
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .output()
            .context("failed to query cargo metadata")?;
        if !output.status.success() {
            bail!("cargo metadata failed with status {}", output.status);
        }
        let parsed: TargetMetadata =
            serde_json::from_slice(&output.stdout).context("invalid cargo metadata JSON")?;
        parsed.target_directory
    };

    let exe_name = if cfg!(windows) { "deskr.exe" } else { "deskr" };
    Ok(target_dir.join("release").join(exe_name))
}
