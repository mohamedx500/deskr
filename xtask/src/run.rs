//! `cargo xtask run` implementation.

use std::ffi::OsString;
use std::process::Command;

use anyhow::{Context, bail};

/// Builds and runs `deskr` with forwarded CLI arguments.
pub fn execute(args: &[String]) -> anyhow::Result<()> {
    let forwarded = if args.first().map(String::as_str) == Some("--") {
        &args[1..]
    } else {
        args
    };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut cmd = Command::new(cargo);
    cmd.args(["run", "-p", "deskr", "--"]);
    if forwarded.is_empty() {
        cmd.arg("--help");
    } else {
        cmd.args(forwarded);
    }
    let status = cmd
        .status()
        .context("failed to invoke cargo run -p deskr")?;
    if !status.success() {
        bail!("deskr exited with status {status}");
    }
    Ok(())
}
