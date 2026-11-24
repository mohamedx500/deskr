//! Live `WinSta0\Default` Spike S1 & R3 5-Scenario Matrix verification runner.

mod invariants;
mod r3_matrix;
mod s1_probes;

use std::path::{Path, PathBuf};
use std::time::Duration;

use deskr_core::{DesktopIconSnapshot, IconHideMechanism, StateJournal};
use deskr_platform::{DesktopHost, JournalStore, PlatformError};
use deskr_platform_windows::WindowsDesktopHost;
use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
use deskr_platform_windows::desktop_window::{
    DesktopLayerWindow, DesktopWindowConfig, pump_pending_messages,
};
use deskr_platform_windows::icon_visibility::DesktopStateGuard;
use deskr_platform_windows::journal_store::WindowsJournalStore;

use crate::invariants::capture_invariants;
use crate::r3_matrix::run_r3_matrix;
use crate::s1_probes::run_s1_probes;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = dispatch_spike(&args) {
        eprintln!("s1_spike FAILED: {err}");
        std::process::exit(1);
    }
}

fn dispatch_spike(args: &[String]) -> Result<(), PlatformError> {
    match args.first().map(String::as_str) {
        Some("--sleep-exit-1") => {
            std::thread::sleep(Duration::from_millis(120));
            std::process::exit(1);
        }
        Some("--probe-window") => run_probe_window(),
        Some("--sim-host") => {
            let journal_path = parse_journal_arg(&args[1..])?;
            run_sim_host(&journal_path)
        }
        Some("--s1-only") => {
            let _attach = ensure_default_desktop_on_current_thread()?;
            let s1 = run_s1_probes()?;
            print_s1_report(&s1);
            Ok(())
        }
        Some("--run-all") | None => run_all(),
        Some(other) => Err(PlatformError::OperationFailed(format!(
            "unknown s1_spike flag '{other}'"
        ))),
    }
}

fn parse_journal_arg(rest: &[String]) -> Result<PathBuf, PlatformError> {
    if rest.len() == 2 && rest[0] == "--journal" {
        return Ok(PathBuf::from(&rest[1]));
    }
    Err(PlatformError::OperationFailed(
        "--sim-host requires --journal <path>".into(),
    ))
}

fn run_probe_window() -> Result<(), PlatformError> {
    let _attach = ensure_default_desktop_on_current_thread()?;
    let hierarchy = WindowsDesktopHost.detect_desktop_hierarchy()?;
    let cfg = DesktopWindowConfig {
        title: "deskr_winevent_probe".into(),
        x: 0,
        y: 0,
        width: 1,
        height: 1,
        ..DesktopWindowConfig::default()
    };
    let win = DesktopLayerWindow::create(hierarchy.desktop_root_hwnd, &cfg)?;
    win.pump_messages_for(Duration::from_millis(40));
    drop(win);
    Ok(())
}

fn run_sim_host(journal_path: &Path) -> Result<(), PlatformError> {
    let _attach = ensure_default_desktop_on_current_thread()?;
    let mut host = WindowsDesktopHost;
    let store = WindowsJournalStore::new(journal_path);
    let hierarchy = host.detect_desktop_hierarchy()?;
    let _win =
        DesktopLayerWindow::create(hierarchy.desktop_root_hwnd, &DesktopWindowConfig::default())?;
    let baseline = host.desktop_icon_state()?;
    let mut journal = StateJournal::new(2, std::process::id(), 1_700_000_002);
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

    loop {
        pump_pending_messages();
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn run_all() -> Result<(), PlatformError> {
    let _attach = ensure_default_desktop_on_current_thread()?;
    let _safety_guard = DesktopStateGuard::capture()?;

    let spike_exe = std::env::current_exe()
        .map_err(|e| PlatformError::OperationFailed(format!("current_exe: {e}")))?;
    let deskr_exe = resolve_deskr_exe(&spike_exe)?;
    let scratch_dir = spike_exe
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("s1_spike_tmp");

    let baseline = capture_invariants()?;
    let s1 = run_s1_probes()?;
    print_s1_report(&s1);

    let r3 = run_r3_matrix(&baseline, &scratch_dir, &deskr_exe, &spike_exe)?;
    let _ = std::fs::remove_dir_all(&scratch_dir);
    print_r3_report(&r3);
    Ok(())
}

fn print_s1_report(r: &s1_probes::S1ProbeReport) {
    println!("=== S1 Desktop-Layer Verification ===");
    println!("thread_desktop        : {}", r.thread_desktop);
    println!("topology              : {}", r.topology);
    println!("progman_hwnd          : {:#x}", r.progman_hwnd);
    println!("defview_hwnd          : {:?}", r.defview_hwnd);
    println!("listview_hwnd         : {:?}", r.listview_hwnd);
    println!("workerw_hwnd          : {:?}", r.workerw_hwnd);
    println!("window_create_ms      : {:.2}", r.create_ms);
    println!(
        "z_order_valid         : {} (win={:?}, progman={:?}, app={:?})",
        r.z_order_valid, r.window_z_index, r.progman_z_index, r.lowest_app_z_index
    );
    println!("excluded_taskbar_alt  : {}", r.excluded_taskbar_alttab);
    println!("not_cloaked           : {}", r.not_cloaked);
    println!(
        "survived_win_d        : {} (z_valid={})",
        r.survived_win_d, r.win_d_z_valid_after_toggle
    );
    println!("win_events_outofctx   : {}", r.win_events_observed);
    println!(
        "wm_dpichanged         : count={}, dpi={}",
        r.dpi_changed_count, r.dpi_after_synthetic_change
    );
}

fn print_r3_report(results: &[r3_matrix::R3ScenarioResult]) {
    println!("=== R3 5-Scenario Matrix ===");
    for row in results {
        println!(
            "[{}] {} ({:.1} ms) - {}",
            if row.passed { "PASS" } else { "FAIL" },
            row.name,
            row.elapsed_ms,
            row.detail
        );
    }
}

fn resolve_deskr_exe(spike_exe: &Path) -> Result<PathBuf, PlatformError> {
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
