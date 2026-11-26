//! Command-line argument parser for `deskr`.

use anyhow::bail;
use deskr_core::brand::{PRODUCT_DISPLAY_NAME, PRODUCT_NAME};

/// Parsed CLI command mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run resident desktop host (`--host`), or fast probe (`--host --dry-run`).
    Host {
        /// When `true`, runs startup self-heal and metadata init then exits immediately.
        dry_run: bool,
    },
    /// Run Control Center UI (`--center`), optionally targeting a tab and box.
    Center {
        /// Optional initial tab (`boxes` or `settings`).
        tab: Option<String>,
        /// Optional initial box ID to select.
        box_id: Option<u64>,
    },
    /// Run watchdog restorer (`--guard`).
    Guard {
        /// Optional host process ID to monitor.
        pid: Option<u32>,
        /// Optional explicit path to `journal.json`.
        journal: Option<String>,
        /// Optional clean-shutdown Win32 event name shared with `--host`.
        clean_event: Option<String>,
        /// Optional explicit path to `crash_history.json`.
        crash_history: Option<String>,
    },
    /// Run one-off background worker (`--worker`).
    Worker {
        /// Optional job name.
        job: Option<String>,
    },
    /// Restore journaled Windows defaults (`--restore-defaults`).
    RestoreDefaults {
        /// Optional explicit path to `journal.json`.
        journal: Option<String>,
    },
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
        "--host" => parse_host_args(iter),
        "--center" => parse_center_args(iter),
        "--guard" => parse_guard_args(iter),
        "--worker" => parse_worker_args(iter),
        "--restore-defaults" => parse_restore_args(iter),
        "ext" => parse_ext_args(iter),
        "--help" | "-h" => {
            reject_trailing(iter, &first)?;
            Ok(Command::Help)
        }
        "--version" | "-V" => {
            reject_trailing(iter, &first)?;
            Ok(Command::Version)
        }
        other => bail!("unknown argument '{other}'; run '{PRODUCT_NAME} --help' for usage"),
    }
}

fn parse_host_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let mut dry_run = false;
    if let Some(flag) = iter.next() {
        if flag == "--dry-run" {
            dry_run = true;
        } else {
            bail!("unexpected trailing argument '{flag}' for --host");
        }
    }
    reject_trailing(iter, "--host")?;
    Ok(Command::Host { dry_run })
}

fn parse_center_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let mut tab = None;
    let mut box_id = None;
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--tab" if tab.is_none() => {
                let Some(val) = iter.next() else {
                    bail!("--center --tab requires 'boxes' or 'settings'");
                };
                if val != "boxes" && val != "settings" {
                    bail!("invalid --center --tab '{val}'; expected 'boxes' or 'settings'");
                }
                tab = Some(val);
            }
            "--box" if box_id.is_none() => {
                let Some(val) = iter.next() else {
                    bail!("--center --box requires a numeric box id");
                };
                box_id = Some(val.parse::<u64>()?);
            }
            other => bail!("unexpected --center argument '{other}'"),
        }
    }
    Ok(Command::Center { tab, box_id })
}

fn reject_trailing<I>(mut iter: I, context: &str) -> anyhow::Result<()>
where
    I: Iterator<Item = String>,
{
    if let Some(extra) = iter.next() {
        bail!("unexpected trailing argument '{extra}' for {context}");
    }
    Ok(())
}

fn parse_guard_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let mut pid = None;
    let mut journal = None;
    let mut clean_event = None;
    let mut crash_history = None;
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--pid" if pid.is_none() => {
                let Some(val) = iter.next() else {
                    bail!("--guard --pid requires a numeric process id");
                };
                pid = Some(val.parse::<u32>()?);
            }
            "--journal" if journal.is_none() => {
                let Some(val) = iter.next() else {
                    bail!("--guard --journal requires a file path");
                };
                journal = Some(val);
            }
            "--clean-event" if clean_event.is_none() => {
                let Some(val) = iter.next() else {
                    bail!("--guard --clean-event requires an event name");
                };
                clean_event = Some(val);
            }
            "--crash-history" if crash_history.is_none() => {
                let Some(val) = iter.next() else {
                    bail!("--guard --crash-history requires a file path");
                };
                crash_history = Some(val);
            }
            other => bail!("unexpected --guard argument '{other}'"),
        }
    }
    Ok(Command::Guard {
        pid,
        journal,
        clean_event,
        crash_history,
    })
}

fn parse_restore_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let mut journal = None;
    if let Some(flag) = iter.next() {
        if flag == "--journal" {
            let Some(val) = iter.next() else {
                bail!("--restore-defaults --journal requires a file path");
            };
            journal = Some(val);
        } else {
            bail!("unexpected trailing argument '{flag}' for --restore-defaults");
        }
    }
    reject_trailing(iter, "--restore-defaults")?;
    Ok(Command::RestoreDefaults { journal })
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
    reject_trailing(iter, "--worker")?;
    Ok(Command::Worker { job })
}

fn parse_ext_args<I>(mut iter: I) -> anyhow::Result<Command>
where
    I: Iterator<Item = String>,
{
    let Some(sub) = iter.next() else {
        bail!("'ext' requires a subcommand: new, validate, or pack");
    };
    let ctor = match sub.as_str() {
        "new" => ExtCommand::New,
        "validate" => ExtCommand::Validate,
        "pack" => ExtCommand::Pack,
        other => bail!("unknown ext subcommand '{other}'"),
    };
    let Some(target) = iter.next() else {
        bail!("'ext {sub}' requires a target name or path");
    };
    reject_trailing(iter, &format!("ext {sub}"))?;
    Ok(Command::Ext(ctor(target)))
}

/// Formats the CLI usage banner using the centralized product name.
#[must_use]
pub fn help_text() -> String {
    format!(
        "{PRODUCT_DISPLAY_NAME} {version}\n\
         \n\
         Usage:\n\
         \x20 {PRODUCT_NAME} --host [--dry-run]\n\
         \x20 {PRODUCT_NAME} --center\n\
         \x20 {PRODUCT_NAME} --guard [--pid <PID>] [--journal <PATH>] [--clean-event <NAME>] [--crash-history <PATH>]\n\
         \x20 {PRODUCT_NAME} --worker [--job <JOB>]\n\
         \x20 {PRODUCT_NAME} --restore-defaults [--journal <PATH>]\n\
         \x20 {PRODUCT_NAME} ext <new|validate|pack> <TARGET>\n\
         \x20 {PRODUCT_NAME} --help | --version",
        version = env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> anyhow::Result<Command> {
        parse_args(args.iter().map(|s| (*s).to_owned()))
    }

    #[test]
    fn rejects_trailing_arguments_across_all_commands() {
        let trailing_cases: &[&[&str]] = &[
            &["--host", "--bogus"],
            &["--host", "--dry-run", "--bogus"],
            &["--center", "--bogus"],
            &["--guard", "--pid", "42", "--bogus"],
            &["--guard", "--bogus"],
            &["--worker", "--job", "matte", "--bogus"],
            &["--worker", "--bogus"],
            &["--restore-defaults", "--bogus"],
            &["--restore-defaults", "--journal", "j.json", "--bogus"],
            &["ext", "new", "demo", "--bogus"],
            &["ext", "validate", "demo", "--bogus"],
            &["ext", "pack", "demo", "--bogus"],
            &["--help", "--bogus"],
            &["-h", "--bogus"],
            &["--version", "--bogus"],
            &["-V", "--bogus"],
        ];
        for case in trailing_cases {
            assert!(parse(case).is_err(), "expected error for {case:?}");
        }
    }

    #[test]
    fn ext_validates_subcommand_before_missing_target() {
        let err = parse(&["ext", "bogus"]).expect_err("expected unknown ext subcommand");
        assert!(
            err.to_string().contains("unknown ext subcommand 'bogus'"),
            "unexpected error message: {err}"
        );

        let missing_target = parse(&["ext", "new"]).expect_err("expected missing target");
        assert!(
            missing_target
                .to_string()
                .contains("'ext new' requires a target name or path"),
            "unexpected error message: {missing_target}"
        );
    }

    #[test]
    fn center_accepts_optional_tab_and_box_flags() {
        assert_eq!(
            parse(&["--center", "--tab", "boxes", "--box", "7"]).ok(),
            Some(Command::Center {
                tab: Some("boxes".into()),
                box_id: Some(7),
            })
        );
        assert_eq!(
            parse(&["--center", "--tab", "settings"]).ok(),
            Some(Command::Center {
                tab: Some("settings".into()),
                box_id: None,
            })
        );
        assert!(parse(&["--center", "--tab", "unknown"]).is_err());
    }
}
