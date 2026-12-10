#![forbid(unsafe_code)]
#![cfg_attr(not(test), windows_subsystem = "windows")]
//! Single-binary CLI dispatcher for `deskr`.

#[cfg(windows)]
mod center_launcher;
#[cfg(windows)]
mod center_runtime;
#[cfg(windows)]
mod center_thumbs;
mod cli;
mod crash_hook;
#[cfg(windows)]
mod host_adapter;
#[cfg(windows)]
mod host_dnd;
#[cfg(windows)]
mod host_dnd_ops;
#[cfg(windows)]
mod host_hotkeys;
#[cfg(windows)]
mod host_input;
#[cfg(windows)]
mod host_input_actions;
#[cfg(windows)]
mod host_item_drag;
#[cfg(windows)]
mod host_live_wallpaper;
#[cfg(windows)]
mod host_menus;
#[cfg(windows)]
mod host_menus_build;
#[cfg(windows)]
mod host_portal;
#[cfg(windows)]
mod host_render;
#[cfg(windows)]
mod host_render_scene;
#[cfg(windows)]
mod host_runtime;
#[cfg(windows)]
mod host_runtime_init;
#[cfg(windows)]
mod host_surface;
#[cfg(windows)]
mod host_unboxed;
#[cfg(windows)]
mod host_unboxed_drag;
#[cfg(windows)]
mod host_widgets;
#[cfg(windows)]
mod host_widgets_ops;

use cli::{Command, help_text, parse_args};
use crash_hook::{
    init_logging, install_panic_hook, record_last_host_error, resolve_storage_paths,
};
use deskr_core::BoxId;
use deskr_core::brand::PRODUCT_NAME;
use deskr_core::config::LoggingConfig;
use deskr_features::contract_summary;
use deskr_guard::GuardOptions;
use deskr_ipc::PROTOCOL_VERSION;
#[cfg(target_os = "windows")]
use deskr_platform::JournalStore;
use deskr_platform::{DesktopHost, JsonCrashHistoryStore};

fn main() -> anyhow::Result<()> {
    let command = match parse_args(std::env::args().skip(1)) {
        Ok(cmd) => cmd,
        Err(err) => {
            attach_cli_console();
            return Err(err);
        }
    };
    if matches!(
        command,
        Command::Help | Command::Version | Command::RestoreDefaults { .. }
            | Command::Worker { .. } | Command::Host { dry_run: true }
    ) {
        attach_cli_console();
    }
    let is_host_cmd = matches!(command, Command::Host { dry_run: false });
    let cmd_paths = (!matches!(command, Command::Help | Command::Version | Command::Host { dry_run: true })).then(|| {
        let paths = resolve_command_storage_paths(&command);
        install_panic_hook(&paths.logs_dir);
        if !is_host_cmd {
            let _ = init_logging(&paths, &LoggingConfig::default());
        }
        paths
    });
    let result = dispatch(command);
    if let Err(ref err) = result {
        tracing::error!(error = %err, "deskr command failed");
        if is_host_cmd && let Some(ref paths) = cmd_paths {
            record_last_host_error(&paths.logs_dir, &format!("Host engine exited with error: {err}"));
        }
    }
    result
}

fn attach_cli_console() {
    #[cfg(target_os = "windows")]
    {
        deskr_platform_windows::console::attach_parent_console_if_unredirected();
    }
}

fn resolve_command_storage_paths(command: &Command) -> deskr_core::StoragePaths {
    if std::env::var_os("DESKR_DATA_DIR").is_none() {
        let journal_hint = match command {
            Command::Guard { journal, .. } | Command::RestoreDefaults { journal } => {
                journal.as_deref()
            }
            _ => None,
        };
        if let Some(j_path) = journal_hint
            && let Some(parent) = std::path::Path::new(j_path).parent()
            && !parent.as_os_str().is_empty()
        {
            return deskr_core::StoragePaths::from_root(parent.to_path_buf(), false);
        }
    }
    resolve_storage_paths()
}

fn dispatch(command: Command) -> anyhow::Result<()> {
    let _contract = contract_summary(BoxId(0));
    tracing::debug!(
        product = PRODUCT_NAME,
        ipc = PROTOCOL_VERSION,
        "dispatching"
    );
    match command {
        Command::Host { dry_run } => run_host_mode(dry_run),
        Command::Center { tab, box_id } => {
            #[cfg(windows)]
            {
                center_runtime::run_center_window(tab.as_deref(), box_id)
            }
            #[cfg(not(windows))]
            {
                let _ = (tab, box_id);
                Ok(deskr_center::run(false)?)
            }
        }
        Command::Guard { pid, session_id, journal, clean_event, crash_history } => {
            run_guard_mode(
                pid,
                session_id,
                journal.as_deref(),
                clean_event.as_deref(),
                crash_history.as_deref(),
            )
        }
        Command::Worker { job } => run_worker_mode(job.as_deref()),
        Command::RestoreDefaults { journal } => run_restore_defaults(journal.as_deref()),
        Command::Shutdown => run_shutdown_command(),
        Command::DesktopAction(action) => {
            #[cfg(windows)]
            { host_menus::run_desktop_action_ipc(action) }
            #[cfg(not(windows))]
            { let _ = action; Ok(()) }
        }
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

fn run_guard_mode(
    pid: Option<u32>,
    session_id: Option<u64>,
    journal: Option<&str>,
    clean_event: Option<&str>,
    crash_history: Option<&str>,
) -> anyhow::Result<()> {
    let paths = resolve_storage_paths();
    let crash_path = crash_history
        .map(std::path::PathBuf::from)
        .unwrap_or(paths.crash_history_json);
    let crash_store = JsonCrashHistoryStore::new(crash_path);

    #[cfg(target_os = "windows")]
    {
        let store = windows_journal_store(journal);
        let watchdog = deskr_platform_windows::journal_store::WindowsProcessWatchdog;
        let _ = deskr_guard::run_monitored(GuardOptions {
            host_pid: pid,
            expected_session_id: session_id,
            journal: Some(&store),
            watchdog: Some(&watchdog),
            clean_event_name: clean_event,
            crash_history: Some(&crash_store),
            now_epoch_secs: None,
            crash_window_secs: 300,
            crash_threshold: 3,
        })?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (session_id, journal, clean_event, crash_store);
        Ok(deskr_guard::run(pid, None, None)?)
    }
}

fn run_worker_mode(job: Option<&str>) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        let codec = deskr_platform_windows::wic_preblur::WindowsPreblurCodec;
        Ok(deskr_worker::run_with_codec(job, &codec)?)
    }
    #[cfg(target_os = "linux")]
    {
        let codec = deskr_platform_linux::LinuxPlatformStub;
        Ok(deskr_worker::run_with_codec(job, &codec)?)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Ok(deskr_worker::run(job)?)
    }
}

fn run_shutdown_command() -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(mut client) =
            deskr_platform_windows::ipc_client::WindowsIpcClient::connect_default(
                deskr_ipc::ClientMode::Cli,
                500,
            )
        {
            let _ = client.request(deskr_ipc::IpcRequest::Shutdown);
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(())
    }
}

fn run_restore_defaults(journal: Option<&str>) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        if journal.is_none()
            && let Ok(mut client) =
                deskr_platform_windows::ipc_client::WindowsIpcClient::connect_default(
                    deskr_ipc::ClientMode::Cli,
                    500,
                )
            && matches!(
                client.request(deskr_ipc::IpcRequest::RestoreDefaults),
                Ok(deskr_ipc::IpcResponse::Ack)
            )
        {
            println!("{PRODUCT_NAME}: restored Windows defaults via running host IPC");
            return Ok(());
        }
        let _attachment =
            deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread()?;
        let store = windows_journal_store(journal);
        store.restore_defaults()?;
        let autostart = host_runtime_init::active_windows_autostart_manager();
        let _ = store.restore_autostart_with(&autostart);
        autostart.cleanup_test_subkey();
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
        None => deskr_platform_windows::journal_store::WindowsJournalStore::new(
            resolve_storage_paths().journal_json,
        ),
    }
}

fn run_host_mode(dry_run: bool) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        if !dry_run {
            return host_runtime::run_resident_host();
        }
        let paths = resolve_storage_paths();
        if paths.is_portable {
            let _ = std::fs::create_dir_all(&paths.root_dir);
        }
        let store = windows_journal_store(None);
        let _healed = deskr_host::startup_self_heal(&store)?;
        let mut host = deskr_platform_windows::WindowsDesktopHost;
        let _renderer = deskr_render_d2d::D2dRenderer::default();
        let host_ref: &mut dyn DesktopHost = &mut host;
        Ok(deskr_host::run(host_ref, true)?)
    }
    #[cfg(target_os = "linux")]
    {
        let _ = dry_run;
        let mut host = deskr_platform_linux::LinuxPlatformStub;
        let host_ref: &mut dyn DesktopHost = &mut host;
        Ok(deskr_host::run(host_ref, true)?)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = dry_run;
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
        Ok(deskr_host::run(host_ref, true)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_four_modes_and_restore_defaults() {
        assert_eq!(
            parse_args(["--host".into()]).ok(),
            Some(Command::Host { dry_run: false })
        );
        assert_eq!(
            parse_args(["--host".into(), "--dry-run".into()]).ok(),
            Some(Command::Host { dry_run: true })
        );
        assert_eq!(
            parse_args(["--center".into()]).ok(),
            Some(Command::Center {
                tab: None,
                box_id: None
            })
        );
        assert_eq!(
            parse_args(["--guard".into(), "--pid".into(), "42".into()]).ok(),
            Some(Command::Guard { pid: Some(42), session_id: None, journal: None, clean_event: None, crash_history: None })
        );
        assert_eq!(
            parse_args([
                "--guard".into(), "--pid".into(), "42".into(), "--session".into(), "77".into(),
                "--journal".into(), "j.json".into(), "--clean-event".into(), "Local\\ev".into(),
            ])
            .ok(),
            Some(Command::Guard { pid: Some(42), session_id: Some(77), journal: Some("j.json".into()), clean_event: Some("Local\\ev".into()), crash_history: None })
        );
        assert_eq!(
            parse_args(["--worker".into(), "--job".into(), "preblur".into()]).ok(),
            Some(Command::Worker {
                job: Some("preblur".into())
            })
        );
        assert_eq!(
            parse_args(["--shutdown".into()]).ok(),
            Some(Command::Shutdown)
        );
        assert_eq!(
            parse_args(["--restore-defaults".into()]).ok(),
            Some(Command::RestoreDefaults { journal: None })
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
