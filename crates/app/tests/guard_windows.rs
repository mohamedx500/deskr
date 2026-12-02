//! Integration tests for `--guard` watchdog, `--restore-defaults`, and 3-crash Safe Mode.
#![cfg(windows)]
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context;
use deskr_core::brand::guard_clean_event_name;
use deskr_core::{CrashHistory, DesktopIconSnapshot, IconHideMechanism, StateJournal};
use deskr_host::startup_self_heal_with_crashes;
use deskr_ipc::{ClientMode, IpcRequest, IpcResponse};
use deskr_platform::{JsonCrashHistoryStore, SystemMetadata};
use deskr_platform_windows::desktop_attach::{
    DesktopChildProcess, ensure_default_desktop_on_current_thread, spawn_on_default_desktop,
};
use deskr_platform_windows::desktop_window_state::wait_idle_pumping_messages;
use deskr_platform_windows::icon_visibility::DesktopStateGuard;
use deskr_platform_windows::ipc_client::WindowsIpcClient;
use deskr_platform_windows::journal_store::WindowsJournalStore;
use deskr_platform_windows::security::{NamedCleanExitEvent, WindowsSystemMetadata};
use deskr_platform_windows::single_instance::WindowsSingleInstanceLock;

static GUARD_SEQ: AtomicU64 = AtomicU64::new(1);
static DESKTOP_LOCK: Mutex<()> = Mutex::new(());

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(label: &str) -> anyhow::Result<Self> {
        let seq = GUARD_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "deskr_guard_test_{label}_{}_{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn guard_clean_exit_event_skips_restore_and_crash_recording() -> anyhow::Result<()> {
    let _lock = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _desk_guard = DesktopStateGuard::capture()?;
    let dir = TempDirGuard::new("clean")?;
    let exe = Path::new(env!("CARGO_BIN_EXE_deskr"));
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let j_clean = dir.0.join("journal_clean.json");
    let c_clean = dir.0.join("crashes_clean.json");
    sample_dirty_journal(10, 9999).save_atomic(&j_clean)?;

    let (hold_ev, sacrificial) = spawn_waiting_target(exe, &sid, &dir.0, 1)?;
    let clean_ev_name = guard_clean_event_name(&sid, sacrificial.pid());
    let clean_ev = NamedCleanExitEvent::create(&clean_ev_name, &sid)?;
    let guard_clean = spawn_guard_for(exe, sacrificial.pid(), &j_clean, &clean_ev_name, &c_clean)?;

    clean_ev.signal()?;
    assert_eq!(guard_clean.wait()?, 0);
    hold_ev.signal()?;
    let _ = sacrificial.wait_timeout(2000);
    let loaded = StateJournal::load(&j_clean)?.context("missing journal")?;
    assert!(!loaded.clean_exit);
    assert!(!c_clean.exists());
    Ok(())
}

#[test]
fn guard_forced_terminate_restores_journal_and_triggers_safe_mode() -> anyhow::Result<()> {
    let _lock = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _desk_guard = DesktopStateGuard::capture()?;
    let dir = TempDirGuard::new("kill")?;
    let exe = Path::new(env!("CARGO_BIN_EXE_deskr"));
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let j_kill = dir.0.join("journal_kill.json");
    let c_kill = dir.0.join("crashes_kill.json");
    let (_hold_ev, victim) = spawn_waiting_target(exe, &sid, &dir.0, 2)?;
    sample_dirty_journal(20, victim.pid()).save_atomic(&j_kill)?;
    let kill_ev_name = guard_clean_event_name(&sid, victim.pid());
    let _kill_ev = NamedCleanExitEvent::create(&kill_ev_name, &sid)?;
    let guard_kill = spawn_guard_for(exe, victim.pid(), &j_kill, &kill_ev_name, &c_kill)?;

    victim.terminate(1)?;
    assert_eq!(guard_kill.wait()?, 0);
    let healed_j = StateJournal::load(&j_kill)?.context("missing healed journal")?;
    assert!(
        healed_j.clean_exit
            && healed_j.recovered_by_guard
            && healed_j.recovery_actor == Some(deskr_core::RecoveryActor::Guard)
    );
    let hist = CrashHistory::load(&c_kill)?.context("missing crash history")?;
    assert_eq!(hist.recent_crashes_epoch_secs.len(), 1);

    verify_offline_restore_and_three_crash_safe_mode(exe, &dir)
}

fn verify_offline_restore_and_three_crash_safe_mode(
    exe: &Path,
    dir: &TempDirGuard,
) -> anyhow::Result<()> {
    let j_cli = dir.0.join("journal_cli.json");
    sample_dirty_journal(30, 7777).save_atomic(&j_cli)?;
    let status = Command::new(exe)
        .args(["--restore-defaults", "--journal", &j_cli.to_string_lossy()])
        .env("DESKR_DATA_DIR", &dir.0)
        .status()?;
    assert!(status.success());
    let cli_healed = StateJournal::load(&j_cli)?.context("missing cli journal")?;
    assert!(
        cli_healed.clean_exit
            && cli_healed.recovery_actor == Some(deskr_core::RecoveryActor::RestoreDefaultsCli)
    );

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_700_000_000, |d| d.as_secs());
    let c_safe = JsonCrashHistoryStore::new(dir.0.join("crashes_safe.json"));
    let j_safe = WindowsJournalStore::new(dir.0.join("journal_safe.json"));
    for i in 0..3u64 {
        sample_dirty_journal(100 + i, 5000 + i as u32).save_atomic(j_safe.path())?;
        let rep = startup_self_heal_with_crashes(&j_safe, &c_safe, now + i * 10, 300, 3)?;
        if i == 2 {
            assert!(rep.safe_mode_active && rep.recent_crash_count == 3);
        }
    }
    Ok(())
}

fn spawn_waiting_target(
    exe: &Path,
    sid: &str,
    dir: &Path,
    tag: u64,
) -> anyhow::Result<(NamedCleanExitEvent, DesktopChildProcess)> {
    let seq = GUARD_SEQ.fetch_add(1, Ordering::Relaxed);
    let hold_ev_name = format!(
        "{}-hold-{tag}-{seq}",
        guard_clean_event_name(sid, std::process::id())
    );
    let hold_journal = dir
        .join(format!("hold_journal_{tag}_{seq}.json"))
        .to_string_lossy()
        .to_string();
    let hold_ev = NamedCleanExitEvent::create(&hold_ev_name, sid)?;
    let child = spawn_on_default_desktop(
        exe,
        &[
            "--guard",
            "--pid",
            &std::process::id().to_string(),
            "--journal",
            &hold_journal,
            "--clean-event",
            &hold_ev_name,
        ],
    )?;
    Ok((hold_ev, child))
}

fn spawn_guard_for(
    exe: &Path,
    pid: u32,
    journal_path: &Path,
    clean_event_name: &str,
    crash_history_path: &Path,
) -> anyhow::Result<DesktopChildProcess> {
    let j_str = journal_path.to_string_lossy().to_string();
    let c_str = crash_history_path.to_string_lossy().to_string();
    Ok(spawn_on_default_desktop(
        exe,
        &[
            "--guard",
            "--pid",
            &pid.to_string(),
            "--journal",
            &j_str,
            "--clean-event",
            clean_event_name,
            "--crash-history",
            &c_str,
        ],
    )?)
}

fn sample_dirty_journal(session_id: u64, host_pid: u32) -> StateJournal {
    let mut j = StateJournal::new(session_id, host_pid, 1_700_000_000);
    j.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    j
}

struct KillChildOnDrop(Option<std::process::Child>);

impl Drop for KillChildOnDrop {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn live_host_single_instance_restore_defaults_ipc_and_clean_shutdown() -> anyhow::Result<()> {
    let _lock = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _desk_guard = DesktopStateGuard::capture()?;
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let _slot = acquire_test_host_slot(&sid)?;
    let dir = TempDirGuard::new("live_host")?;
    let exe = Path::new(env!("CARGO_BIN_EXE_deskr"));

    let mut host_guard = KillChildOnDrop(Some(
        Command::new(exe)
            .arg("--host")
            .env("DESKR_DATA_DIR", &dir.0)
            .env("DESKR_TEST_HEADLESS_DESKTOP", "1")
            .spawn()?,
    ));

    let mut client = connect_host_with_budget(3000)?;
    assert_eq!(client.request(IpcRequest::Ping)?, IpcResponse::Pong);

    let dup = Command::new(exe)
        .arg("--host")
        .env("DESKR_DATA_DIR", &dir.0)
        .env("DESKR_TEST_HEADLESS_DESKTOP", "1")
        .status()?;
    assert!(dup.success());

    let out = Command::new(exe)
        .arg("--restore-defaults")
        .env("DESKR_DATA_DIR", &dir.0)
        .output()?;
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("running host IPC"));
    assert!(matches!(
        client.request(IpcRequest::GetHostStatus)?,
        IpcResponse::HostStatus(st) if !st.desktop_icons_hidden
    ));

    assert_eq!(client.request(IpcRequest::Shutdown)?, IpcResponse::Ack);
    drop(client);
    let exit = host_guard.0.take().context("missing child")?.wait()?;
    assert!(exit.success());
    Ok(())
}

fn connect_host_with_budget(budget_ms: u64) -> anyhow::Result<WindowsIpcClient> {
    let start = std::time::Instant::now();
    loop {
        if let Ok(c) = WindowsIpcClient::connect_default(ClientMode::Cli, 200) {
            return Ok(c);
        }
        anyhow::ensure!(
            start.elapsed().as_millis() < u128::from(budget_ms),
            "timed out connecting to live --host pipe"
        );
        let _ = wait_idle_pumping_messages(std::time::Duration::from_millis(25));
    }
}

#[test]
fn restore_defaults_and_host_dry_run_honor_deskr_data_dir() -> anyhow::Result<()> {
    let _lock = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _desk_guard = DesktopStateGuard::capture()?;
    let exe = Path::new(env!("CARGO_BIN_EXE_deskr"));

    let dir1 = TempDirGuard::new("data_dir_restore")?;
    let j1 = dir1.0.join("journal.json");
    sample_dirty_journal(41, 4100).save_atomic(&j1)?;
    let out1 = Command::new(exe)
        .arg("--restore-defaults")
        .env("DESKR_DATA_DIR", &dir1.0)
        .output()?;
    assert!(out1.status.success());
    let loaded1 = StateJournal::load(&j1)?.context("missing journal in DESKR_DATA_DIR")?;
    assert!(
        loaded1.clean_exit
            && loaded1.recovery_actor == Some(deskr_core::RecoveryActor::RestoreDefaultsCli)
    );

    let dir2 = TempDirGuard::new("data_dir_dry_run")?;
    let j2 = dir2.0.join("journal.json");
    sample_dirty_journal(42, 4200).save_atomic(&j2)?;
    let out2 = Command::new(exe)
        .args(["--host", "--dry-run"])
        .env("DESKR_DATA_DIR", &dir2.0)
        .output()?;
    assert!(out2.status.success());
    let loaded2 = StateJournal::load(&j2)?.context("missing dry-run journal in DESKR_DATA_DIR")?;
    assert!(loaded2.clean_exit);
    Ok(())
}

#[test]
fn rapid_subsecond_host_kills_trigger_safe_mode() -> anyhow::Result<()> {
    let _lock = DESKTOP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _desk = ensure_default_desktop_on_current_thread()?;
    let _desk_guard = DesktopStateGuard::capture()?;
    let sid = WindowsSystemMetadata.current_user_sid()?;
    let _slot = acquire_test_host_slot(&sid)?;
    let dir = TempDirGuard::new("rapid_crash")?;
    fs::write(
        dir.0.join("config.toml"),
        "schema_version = 1\n[general]\nhide_desktop_icons = false\n",
    )?;
    let exe = Path::new(env!("CARGO_BIN_EXE_deskr"));
    let journal_path = dir.0.join("journal.json");
    let crash_path = dir.0.join("crash_history.json");
    let mut seen_sessions = BTreeSet::new();

    for expected_crashes in 1..=3usize {
        let mut child_guard = KillChildOnDrop(Some(
            Command::new(exe)
                .arg("--host")
                .env("DESKR_DATA_DIR", &dir.0)
                .env("DESKR_TEST_HEADLESS_DESKTOP", "1")
                .spawn()?,
        ));
        let mut client = connect_host_with_budget(3000)?;
        assert_eq!(client.request(IpcRequest::Ping)?, IpcResponse::Pong);
        drop(client);
        let j = StateJournal::load(&journal_path)?.context("missing host journal")?;
        seen_sessions.insert(j.session_id);

        let mut child = child_guard.0.take().context("missing host child")?;
        child.kill()?;
        let _ = child.wait();
        wait_for_crash_count(&crash_path, expected_crashes)?;
    }

    assert_eq!(seen_sessions.len(), 3);
    let hist = CrashHistory::load(&crash_path)?.context("missing crash_history")?;
    assert_eq!(hist.recent_crashes_epoch_secs.len(), 3);
    assert!(hist.safe_mode_active);
    Ok(())
}

fn wait_for_crash_count(crash_path: &Path, expected: usize) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    loop {
        if let Ok(Some(hist)) = CrashHistory::load(crash_path)
            && hist.recent_crashes_epoch_secs.len() >= expected
        {
            return Ok(());
        }
        anyhow::ensure!(
            start.elapsed().as_millis() < 3000,
            "timed out waiting for --guard to record crash #{expected}"
        );
        let _ = wait_idle_pumping_messages(std::time::Duration::from_millis(15));
    }
}

fn acquire_test_host_slot(
    sid: &str,
) -> anyhow::Result<Box<dyn deskr_platform::SingleInstanceGuard>> {
    let slot_name = format!("Local\\deskr-test-host-slot-{sid}");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        match deskr_platform::SingleInstanceLock::try_acquire(
            &WindowsSingleInstanceLock,
            &slot_name,
        )? {
            deskr_platform::SingleInstanceOutcome::Acquired(guard) => return Ok(guard),
            deskr_platform::SingleInstanceOutcome::AlreadyRunning => {
                anyhow::ensure!(
                    std::time::Instant::now() < deadline,
                    "timed out waiting for peer deskr test host slot"
                );
                let _ = wait_idle_pumping_messages(std::time::Duration::from_millis(50));
            }
        }
    }
}
