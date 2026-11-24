#![forbid(unsafe_code)]
//! Single-binary CLI dispatcher for `deskr`.

mod cli;

use cli::{Command, ExtCommand, help_text, parse_args};
use deskr_core::BoxId;
use deskr_core::brand::PRODUCT_NAME;
use deskr_features::contract_summary;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::DesktopHost;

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
        Command::Guard { pid } => Ok(deskr_guard::run(pid, None)?),
        Command::Worker { job } => Ok(deskr_worker::run(job.as_deref())?),
        Command::RestoreDefaults => {
            println!("{PRODUCT_NAME}: restore-defaults baseline stub (Phase 1)");
            Ok(())
        }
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

fn run_host_mode() -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let mut host = deskr_platform_windows::WindowsPlatformStub;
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
            Some(Command::Guard { pid: Some(42) })
        );
        assert_eq!(
            parse_args(["--worker".into(), "--job".into(), "matte".into()]).ok(),
            Some(Command::Worker {
                job: Some("matte".into())
            })
        );
        assert_eq!(
            parse_args(["--restore-defaults".into()]).ok(),
            Some(Command::RestoreDefaults)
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
