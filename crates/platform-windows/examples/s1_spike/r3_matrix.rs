//! R3 5-Scenario Desktop Icon Visibility & Restoration Verification Matrix.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use deskr_core::{DesktopIconSnapshot, IconHideMechanism, StateJournal};
use deskr_platform::{DesktopHost, JournalStore, PlatformError};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::spawn_on_default_desktop;
use deskr_platform_windows::desktop_hierarchy::detect_desktop_hierarchy;
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::icon_visibility::{read_desktop_icon_state, set_desktop_icons_visible};
use deskr_platform_windows::journal_store::WindowsJournalStore;
use deskr_platform_windows::shell_watcher::ShellWatcherWindow;

use crate::invariants::{
    ExplorerSafetyGuard, InvariantTuple, capture_invariants, restart_explorer_and_wait,
    verify_invariants_restored,
};

#[derive(Debug)]
pub struct R3ScenarioResult {
    pub name: &'static str,
    pub passed: bool,
    pub elapsed_ms: f64,
    pub detail: String,
}

pub fn run_r3_matrix(
    baseline: &InvariantTuple,
    scratch_dir: &Path,
    deskr_exe: &Path,
    spike_exe: &Path,
) -> Result<Vec<R3ScenarioResult>, PlatformError> {
    fs::create_dir_all(scratch_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("create scratch dir: {e}")))?;
    Ok(vec![
        scenario_1_normal_shutdown(baseline, &scratch_dir.join("s1_journal.json"))?,
        scenario_2_forced_kill_guard(
            baseline,
            &scratch_dir.join("s2_journal.json"),
            deskr_exe,
            spike_exe,
        )?,
        scenario_3_explorer_restart(baseline, &scratch_dir.join("s3_journal.json"))?,
        scenario_4_guard_and_restore_defaults(
            baseline,
            &scratch_dir.join("s4_journal.json"),
            deskr_exe,
            spike_exe,
        )?,
        scenario_5_subsequent_launch_self_heal(
            baseline,
            &scratch_dir.join("s5_journal.json"),
            deskr_exe,
        )?,
    ])
}

fn scenario_1_normal_shutdown(
    baseline: &InvariantTuple,
    journal_path: &Path,
) -> Result<R3ScenarioResult, PlatformError> {
    let _ = fs::remove_file(journal_path);
    let t0 = Instant::now();
    let mut host = WindowsDesktopHost;
    let store = WindowsJournalStore::new(journal_path);
    let hierarchy = host.detect_desktop_hierarchy()?;
    let win =
        DesktopLayerWindow::create(hierarchy.desktop_root_hwnd, &DesktopWindowConfig::default())?;

    let mut journal = start_journaled_session(&mut host, &store, 1)?;
    let mid = read_desktop_icon_state()?;
    if mid.defview_visible {
        return Err(PlatformError::OperationFailed(
            "Scenario 1: SHELLDLL_DefView remained visible while session active".into(),
        ));
    }

    win.request_close();
    drop(win);
    host.set_desktop_icons_visible(true)?;
    journal.clean_exit = true;
    store.save(&journal)?;

    verify_invariants_restored(baseline, &capture_invariants()?, "Scenario 1")?;
    let saved = store.load()?.ok_or_else(|| {
        PlatformError::OperationFailed("Scenario 1: missing journal after exit".into())
    })?;
    if !saved.clean_exit {
        return Err(PlatformError::OperationFailed(
            "Scenario 1: journal.clean_exit was false".into(),
        ));
    }
    Ok(R3ScenarioResult {
        name: "1. Normal shutdown",
        passed: true,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        detail: "defview hidden=true -> restored=true, clean_exit=true".into(),
    })
}

fn scenario_2_forced_kill_guard(
    baseline: &InvariantTuple,
    journal_path: &Path,
    deskr_exe: &Path,
    spike_exe: &Path,
) -> Result<R3ScenarioResult, PlatformError> {
    let _ = fs::remove_file(journal_path);
    let j_str = journal_path.to_string_lossy().to_string();
    let sim_host = spawn_on_default_desktop(spike_exe, &["--sim-host", "--journal", &j_str])?;
    wait_until_icons_hidden(Duration::from_secs(4))?;

    let pid_str = sim_host.pid().to_string();
    let guard = spawn_on_default_desktop(
        deskr_exe,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
    )?;
    std::thread::sleep(Duration::from_millis(150));
    if guard.wait_timeout(0)?.is_some() {
        return Err(PlatformError::OperationFailed(
            "Scenario 2: --guard exited prematurely while host was alive".into(),
        ));
    }

    let kill_start = Instant::now();
    sim_host.terminate(1)?;
    let _ = sim_host.wait_timeout(2000)?;
    let guard_code = guard.wait_timeout(2000)?.ok_or_else(|| {
        PlatformError::OperationFailed("Scenario 2: --guard did not finish within 2000ms".into())
    })?;
    let restore_ms = kill_start.elapsed().as_secs_f64() * 1000.0;
    if guard_code != 0 {
        return Err(PlatformError::OperationFailed(format!(
            "Scenario 2: --guard exited with {guard_code}"
        )));
    }

    verify_invariants_restored(baseline, &capture_invariants()?, "Scenario 2")?;
    let store = WindowsJournalStore::new(journal_path);
    let saved = store.load()?.ok_or_else(|| {
        PlatformError::OperationFailed("Scenario 2: journal missing after guard".into())
    })?;
    if !saved.clean_exit {
        return Err(PlatformError::OperationFailed(
            "Scenario 2: --guard left clean_exit=false".into(),
        ));
    }
    Ok(R3ScenarioResult {
        name: "2. Forced termination + --guard",
        passed: true,
        elapsed_ms: restore_ms,
        detail: format!("guard restored icons in {restore_ms:.1} ms (<= 2000 ms budget)"),
    })
}

fn scenario_3_explorer_restart(
    baseline: &InvariantTuple,
    journal_path: &Path,
) -> Result<R3ScenarioResult, PlatformError> {
    let _guard = ExplorerSafetyGuard;
    let t0 = Instant::now();

    let watcher = ShellWatcherWindow::create()?;
    let h1 = detect_desktop_hierarchy()?;
    let mut win =
        DesktopLayerWindow::create(h1.desktop_root_hwnd, &DesktopWindowConfig::default())?;
    set_desktop_icons_visible(false)?;

    let (old_pid, new_pid, restart_dur) = restart_explorer_and_wait()?;
    let post_restart = read_desktop_icon_state()?;
    if !post_restart.defview_visible || post_restart.registry_hide_icons != Some(0) {
        return Err(PlatformError::OperationFailed(format!(
            "Scenario 3a: new explorer did not start visible with HideIcons=0: {post_restart:?}"
        )));
    }

    let pump_until = Instant::now() + Duration::from_millis(1200);
    while Instant::now() < pump_until {
        pump_pending_messages();
        if watcher.taskbar_created_count() > 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let taskbar_count = watcher.taskbar_created_count();
    let h2 = detect_desktop_hierarchy()?;
    if !win.is_valid_and_visible() {
        win = DesktopLayerWindow::create(h2.desktop_root_hwnd, &DesktopWindowConfig::default())?;
    } else {
        win.reattach_to_desktop_root(h2.desktop_root_hwnd)?;
    }
    hide_with_explorer_settle()?;
    set_desktop_icons_visible(true)?;
    drop(win);
    drop(watcher);

    write_dirty_journal(journal_path, 99_999)?;
    let _ = restart_explorer_and_wait()?;
    verify_invariants_restored(baseline, &capture_invariants()?, "Scenario 3b")?;
    let _ = fs::remove_file(journal_path);

    Ok(R3ScenarioResult {
        name: "3. Explorer restart (3a alive + 3b dead)",
        passed: true,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        detail: format!(
            "pid {old_pid}->{new_pid} ({:.0}ms), TaskbarCreated={taskbar_count}, new shell visible",
            restart_dur.as_secs_f64() * 1000.0
        ),
    })
}

fn scenario_4_guard_and_restore_defaults(
    baseline: &InvariantTuple,
    journal_path: &Path,
    deskr_exe: &Path,
    spike_exe: &Path,
) -> Result<R3ScenarioResult, PlatformError> {
    let t0 = Instant::now();
    let j_str = journal_path.to_string_lossy().to_string();

    let sleeper = spawn_on_default_desktop(spike_exe, &["--sleep-exit-1"])?;
    let pid_str = sleeper.pid().to_string();
    write_dirty_journal(journal_path, sleeper.pid())?;
    set_desktop_icons_visible(false)?;
    let guard = spawn_on_default_desktop(
        deskr_exe,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
    )?;
    let g_code = guard
        .wait_timeout(3000)?
        .ok_or_else(|| PlatformError::OperationFailed("Scenario 4a: --guard timed out".into()))?;
    if g_code != 0 {
        return Err(PlatformError::OperationFailed(format!(
            "Scenario 4a: --guard exit {g_code}"
        )));
    }
    verify_invariants_restored(baseline, &capture_invariants()?, "Scenario 4a")?;

    write_dirty_journal(journal_path, 88_888)?;
    set_desktop_icons_visible(false)?;
    let restore =
        spawn_on_default_desktop(deskr_exe, &["--restore-defaults", "--journal", &j_str])?;
    let r_code = restore.wait_timeout(3000)?.ok_or_else(|| {
        PlatformError::OperationFailed("Scenario 4b: --restore-defaults timed out".into())
    })?;
    if r_code != 0 {
        return Err(PlatformError::OperationFailed(format!(
            "Scenario 4b: --restore-defaults exit {r_code}"
        )));
    }
    verify_invariants_restored(baseline, &capture_invariants()?, "Scenario 4b")?;

    Ok(R3ScenarioResult {
        name: "4. Guard recovery & --restore-defaults",
        passed: true,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        detail: "both --guard recovery and --restore-defaults restored defview=true".into(),
    })
}

fn scenario_5_subsequent_launch_self_heal(
    baseline: &InvariantTuple,
    journal_path: &Path,
    deskr_exe: &Path,
) -> Result<R3ScenarioResult, PlatformError> {
    let t0 = Instant::now();
    write_dirty_journal(journal_path, 77_777)?;
    set_desktop_icons_visible(false)?;

    let status = Command::new(deskr_exe)
        .arg("--host")
        .env("DESKR_JOURNAL_PATH", journal_path)
        .status()
        .map_err(|e| PlatformError::OperationFailed(format!("spawn deskr --host: {e}")))?;
    if !status.success() {
        return Err(PlatformError::OperationFailed(format!(
            "Scenario 5: deskr --host exited with {status}"
        )));
    }

    let after_heal = read_desktop_icon_state()?;
    if !after_heal.defview_visible || !after_heal.listview_visible {
        return Err(PlatformError::OperationFailed(format!(
            "Scenario 5: startup self-heal left icons hidden: {after_heal:?}"
        )));
    }
    let store = WindowsJournalStore::new(journal_path);
    let healed_journal = store.load()?.ok_or_else(|| {
        PlatformError::OperationFailed("Scenario 5: journal missing after --host".into())
    })?;
    if !healed_journal.clean_exit {
        return Err(PlatformError::OperationFailed(
            "Scenario 5: journal.clean_exit still false after --host".into(),
        ));
    }
    verify_invariants_restored(baseline, &capture_invariants()?, "Scenario 5")?;

    Ok(R3ScenarioResult {
        name: "5. Subsequent launch self-heal",
        passed: true,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        detail: "deskr.exe --host healed dirty journal & restored defview=true on launch".into(),
    })
}

fn start_journaled_session(
    host: &mut WindowsDesktopHost,
    store: &WindowsJournalStore,
    session_id: u64,
) -> Result<StateJournal, PlatformError> {
    let baseline = host.desktop_icon_state()?;
    let mut journal = StateJournal::new(session_id, std::process::id(), 1_700_000_000 + session_id);
    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: baseline.registry_hide_icons,
        original_f_hide_icons: baseline.shell_hide_icons,
        original_defview_visible: baseline.defview_visible,
        original_listview_visible: baseline.listview_visible,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    store.save(&journal)?;
    host.set_desktop_icons_visible(false)?;
    Ok(journal)
}

fn hide_with_explorer_settle() -> Result<(), PlatformError> {
    for attempt in 0..3 {
        if attempt > 0 {
            for _ in 0..40 {
                pump_pending_messages();
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        if set_desktop_icons_visible(false).is_ok() {
            return Ok(());
        }
    }
    set_desktop_icons_visible(false)
}

fn write_dirty_journal(path: &Path, pid: u32) -> Result<(), PlatformError> {
    let mut journal = StateJournal::new(u64::from(pid), pid, 1_700_000_000);
    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: Some(0),
        original_f_hide_icons: false,
        original_defview_visible: true,
        original_listview_visible: true,
        mechanism: IconHideMechanism::WindowVisibility,
        modified_by_deskr: true,
    });
    WindowsJournalStore::new(path).save(&journal)
}

fn wait_until_icons_hidden(timeout: Duration) -> Result<(), PlatformError> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Ok(state) = read_desktop_icon_state()
            && !state.defview_visible
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err(PlatformError::OperationFailed(
        "timed out waiting for simulated host to hide SHELLDLL_DefView".into(),
    ))
}

/// Resolves sibling `deskr.exe` path in the same Cargo target profile directory.
pub fn resolve_deskr_exe(spike_exe: &Path) -> Result<PathBuf, PlatformError> {
    let candidates = [
        spike_exe
            .parent()
            .and_then(Path::parent)
            .map(|p| p.join("deskr.exe")),
        spike_exe.parent().map(|p| p.join("deskr.exe")),
    ];
    for cand in candidates.into_iter().flatten() {
        if cand.is_file() {
            return Ok(cand);
        }
    }
    Err(PlatformError::OperationFailed(
        "deskr.exe not found next to target profile; run `cargo build -p deskr` first".into(),
    ))
}
