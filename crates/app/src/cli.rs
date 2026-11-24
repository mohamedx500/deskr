//! Command-line argument parser for `deskr`.

use anyhow::bail;
use deskr_core::brand::{PRODUCT_DISPLAY_NAME, PRODUCT_NAME};

/// Parsed CLI command mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run resident desktop host (`--host`).
    Host,
    /// Run Control Center UI (`--center`).
    Center,
    /// Run watchdog restorer (`--guard`).
    Guard {
        /// Optional host process ID to monitor.
        pid: Option<u32>,
    },
    /// Run one-off background worker (`--worker`).
    Worker {
        /// Optional job name.
        job: Option<String>,
    },
    /// Restore journaled Windows defaults (`--restore-defaults`).
    RestoreDefaults,
    /// Extension SDK subcommands (`ext new|validate|pack`).
    Ext(ExtCommand),
    /// Print help text (`--help` / `-h`).
    Help,
    /// Print version string (`--version` / `-V`).
    Version,
}

/// Extension CLI subcommands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtCommand {
    /// Scaffold a new extension directory.
    New(String),
    /// Validate an extension manifest and package layout.
    Validate(String),
    /// Package an extension into `.deskrext`.
    Pack(String),
}

/// Parses CLI arguments (excluding `argv[0]`).
pub fn parse_args<I>(args: I) -> anyhow::Result<Command>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter();
    let Some(first) = iter.next() else {
        return Ok(Command::Help);
    };

    match first.as_str() {
        "--host" => Ok(Command::Host),
        "--center" => Ok(Command::Center),
        "--guard" => parse_guard_args(iter),
        "--worker" => parse_worker_args(iter),
        "--restore-defaults" => Ok(Command::RestoreDefaults),
        "ext" => parse_ext_args(iter),
        "--help" | "-h" => Ok(Command::Help),
        "--version" | "-V" => Ok(Command::Version),
        other => bail!("unknown argument '{other}'; run '{PRODUCT_NAME} --help' for usage"),
    }
}

fn parse_guard_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let mut pid = None;
    if let Some(flag) = iter.next() {
        if flag == "--pid" {
            let Some(val) = iter.next() else {
                bail!("--guard --pid requires a numeric process id");
            };
            pid = Some(val.parse::<u32>()?);
        } else {
            bail!("unexpected --guard argument '{flag}'");
        }
    }
    Ok(Command::Guard { pid })
}

fn parse_worker_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let mut job = None;
    if let Some(flag) = iter.next() {
        if flag == "--job" {
            let Some(val) = iter.next() else {
                bail!("--worker --job requires a job name");
            };
            job = Some(val);
        } else {
            bail!("unexpected --worker argument '{flag}'");
        }
    }
    Ok(Command::Worker { job })
}

fn parse_ext_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let Some(sub) = iter.next() else {
        bail!("'ext' requires a subcommand: new, validate, or pack");
    };
    let Some(target) = iter.next() else {
        bail!("'ext {sub}' requires a target name or path");
    };
    match sub.as_str() {
        "new" => Ok(Command::Ext(ExtCommand::New(target))),
        "validate" => Ok(Command::Ext(ExtCommand::Validate(target))),
        "pack" => Ok(Command::Ext(ExtCommand::Pack(target))),
        other => bail!("unknown ext subcommand '{other}'"),
    }
}

/// Formats the CLI usage banner using the centralized product name.
#[must_use]
pub fn help_text() -> String {
    format!(
        "{PRODUCT_DISPLAY_NAME} {version}\n\
         \n\
         Usage:\n\
         \x20 {PRODUCT_NAME} --host\n\
         \x20 {PRODUCT_NAME} --center\n\
         \x20 {PRODUCT_NAME} --guard [--pid <PID>]\n\
         \x20 {PRODUCT_NAME} --worker [--job <JOB>]\n\
         \x20 {PRODUCT_NAME} --restore-defaults\n\
         \x20 {PRODUCT_NAME} ext <new|validate|pack> <TARGET>\n\
         \x20 {PRODUCT_NAME} --help | --version",
        version = env!("CARGO_PKG_VERSION"),
    )
}
