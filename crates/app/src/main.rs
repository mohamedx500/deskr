#![forbid(unsafe_code)]
//! Single-binary CLI dispatcher for `deskr`.

mod cli;

use cli::{Command, ExtCommand, help_text, parse_args};
use deskr_core::BoxId;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::contract_summary;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::DesktopHost;
#[cfg(target_os = "windows")]
use deskr_platform::JournalStore;

fn main() -> anyhow::Result<()> {
    let command = parse_args(std::env::args().skip(1))?;
    dispatch(command)
}

fn dispatch(command: Command) -> anyhow::Result<()> {
    let _contract = contract_summary(BoxId(0));
    tracing::debug!(
        product = PRODUCT_NAME,
        ipc = PROTOCOL_VERSION,
        "dispatching"
    );
    match command {
        Command::Host => run_host_mode(),
        Command::Center => Ok(deskr_center::run(false)?),
        Command::Guard { pid, journal } => run_guard_mode(pid, journal.as_deref()),
        Command::Worker { job } => Ok(deskr_worker::run(job.as_deref())?),
        Command::RestoreDefaults { journal } => run_restore_defaults(journal.as_deref()),
        Command::Ext(ext) => run_ext_command(ext),
        Command::Help => {
            println!("{}", help_text());
            Ok(())
        }
        Command::Version => {
            println!("{PRODUCT_NAME} {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
    }
}

fn run_guard_mode(pid: Option<u32>, journal: Option<&str>) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let store = windows_journal_store(journal);
        let watchdog = deskr_platform_windows::journal_store::WindowsProcessWatchdog;
        Ok(deskr_guard::run(pid, Some(&store), Some(&watchdog))?)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = journal;
        Ok(deskr_guard::run(pid, None, None)?)
    }
}

fn run_restore_defaults(journal: Option<&str>) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let _attachment =
            deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread()?;
        let store = windows_journal_store(journal);
        store.restore_defaults()?;
        println!("{PRODUCT_NAME}: restored Windows defaults from journal");
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = journal;
        println!("{PRODUCT_NAME}: restore-defaults unavailable on this OS");
        Ok(())
    }
}

#[cfg(target_os = "windows")]
fn windows_journal_store(
    journal: Option<&str>,
) -> deskr_platform_windows::journal_store::WindowsJournalStore {
    match journal {
        Some(path) => deskr_platform_windows::journal_store::WindowsJournalStore::new(path),
        None => deskr_platform_windows::journal_store::WindowsJournalStore::resolve_default(),
    }
}

fn run_host_mode() -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let store = windows_journal_store(None);
        if store.load()?.is_some_and(|entry| entry.needs_recovery()) {
            let _attachment =
                deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread()?;
            let _healed = deskr_host::startup_self_heal(&store)?;
        }
        let mut host = deskr_platform_windows::WindowsDesktopHost;
        let _renderer = deskr_render_d2d::D2dRendererStub;
        let host_ref: &mut dyn DesktopHost = &mut host;
        Ok(deskr_host::run(host_ref, false)?)
    }
    #[cfg(target_os = "linux")]
    {
        let mut host = deskr_platform_linux::LinuxPlatformStub;
        let host_ref: &mut dyn DesktopHost = &mut host;
        Ok(deskr_host::run(host_ref, false)?)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        struct UnsupportedHost;
        impl DesktopHost for UnsupportedHost {
            fn backend_name(&self) -> &'static str {
                "unsupported"
            }

            fn register_box_surface(
                &mut self,
                _box_id: BoxId,
            ) -> Result<(), deskr_platform::PlatformError> {
                Err(deskr_platform::PlatformError::Unsupported(
                    "host backend unavailable on this OS",
                ))
            }
        }
        let mut host = UnsupportedHost;
        let host_ref: &mut dyn DesktopHost = &mut host;
        Ok(deskr_host::run(host_ref, false)?)
    }
}

fn run_ext_command(ext: ExtCommand) -> anyhow::Result<()> {
    match ext {
        ExtCommand::New(name) => {
            println!("{PRODUCT_NAME}: ext new '{name}' stub (Phase 5)");
        }
        ExtCommand::Validate(path) => {
            println!("{PRODUCT_NAME}: ext validate '{path}' stub (Phase 5)");
        }
        ExtCommand::Pack(path) => {
            println!("{PRODUCT_NAME}: ext pack '{path}' stub (Phase 5)");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_four_modes_and_ext_commands() {
        assert_eq!(parse_args(["--host".into()]).ok(), Some(Command::Host));
        assert_eq!(parse_args(["--center".into()]).ok(), Some(Command::Center));
        assert_eq!(
            parse_args(["--guard".into(), "--pid".into(), "42".into()]).ok(),
            Some(Command::Guard {
                pid: Some(42),
                journal: None
            })
        );
        assert_eq!(
            parse_args([
                "--guard".into(),
                "--pid".into(),
                "42".into(),
                "--journal".into(),
                "j.json".into()
            ])
            .ok(),
            Some(Command::Guard {
                pid: Some(42),
                journal: Some("j.json".into())
            })
        );
        assert_eq!(
            parse_args(["--worker".into(), "--job".into(), "matte".into()]).ok(),
            Some(Command::Worker {
                job: Some("matte".into())
            })
        );
        assert_eq!(
            parse_args(["--restore-defaults".into()]).ok(),
            Some(Command::RestoreDefaults { journal: None })
        );
        assert_eq!(
            parse_args(["ext".into(), "validate".into(), "demo".into()]).ok(),
            Some(Command::Ext(ExtCommand::Validate("demo".into())))
        );
    }

    #[test]
    fn help_text_includes_central_product_name() {
        let text = help_text();
        assert!(text.contains(PRODUCT_NAME));
        assert!(text.contains("--host"));
        assert!(text.contains("--restore-defaults"));
    }
}
