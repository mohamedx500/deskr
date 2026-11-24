#![forbid(unsafe_code)]
//! Spike S2 release benchmark orchestrator for `deskr`.

#[cfg(windows)]
mod runner;
#[cfg(windows)]
mod scene_fixture;

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = run_windows_main() {
            eprintln!("s2_spike failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("s2_spike is Windows-only");
    }
}

#[cfg(windows)]
fn run_windows_main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "--mode" {
        let mode = args[1].as_str();
        if mode != "baseline" && mode != "d2d" {
            return Err(format!("unknown mode '{mode}'"));
        }
        let _ = runner::run_child(mode)?;
        return Ok(());
    }
    if !args.is_empty() && args.as_slice() != ["--all"] {
        return Err("usage: s2_spike [--all | --mode baseline|d2d]".to_owned());
    }
    run_all_orchestrator()
}

#[cfg(windows)]
fn run_all_orchestrator() -> Result<(), String> {
    use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
    use deskr_platform_windows::desktop_window_state::count_deskr_windows_on_current_desktop;

    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;

    println!("=== Spike S2 Release Benchmark (WinSta0\\Default, 3 boxes / 60 tiles, 144 Hz) ===");
    for mode in ["baseline", "d2d"] {
        run_single_child_mode(&exe, mode)?;
    }

    let leftover = count_deskr_windows_on_current_desktop();
    println!("leftover_deskr_windows={leftover}");
    if leftover != 0 {
        return Err(format!(
            "detected {leftover} leftover Deskr* windows on WinSta0\\Default"
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn run_single_child_mode(exe: &std::path::Path, mode: &str) -> Result<(), String> {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    use deskr_platform_windows::process_metrics::{GpuEngineMonitor, ThreadWakeupMonitor};

    let mut child = Command::new(exe)
        .args(["--mode", mode])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn {mode}: {e}"))?;

    let stdout = child.stdout.take().ok_or("missing child stdout")?;
    let reader = BufReader::new(stdout);
    let mut gpu_samples = Vec::new();
    let mut wakeup_samples = Vec::new();

    for line_res in reader.lines() {
        let line = line_res.map_err(|e| e.to_string())?;
        if let Some((pid, tid)) = parse_idle_start(&line) {
            let mut gpu_mon = GpuEngineMonitor::for_pid(pid).ok();
            let mut wakeup_mon = ThreadWakeupMonitor::for_thread("s2_spike", tid).ok();
            for _ in 0..2 {
                std::thread::sleep(Duration::from_millis(900));
                if let Some(m) = gpu_mon.as_mut() {
                    gpu_samples.push(m.sample_pct());
                }
                if let Some(m) = wakeup_mon.as_mut() {
                    wakeup_samples.push(m.sample_wakeups_per_sec());
                }
            }
        } else if line.starts_with("S2_RESULT ") {
            let gpu_avg = avg(&gpu_samples);
            let wake_steady = wakeup_samples.last().copied().unwrap_or(0.0);
            println!(
                "{line} idle_gpu_pct={gpu_avg:.3} pdh_wakeups={wakeup_samples:?} pdh_steady_s={wake_steady:.3}"
            );
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("child mode '{mode}' exited with {status}"));
    }
    Ok(())
}

#[cfg(windows)]
fn parse_idle_start(line: &str) -> Option<(u32, u32)> {
    let rest = line.strip_prefix("IDLE_START ")?;
    let mut pid = None;
    let mut tid = None;
    for part in rest.split_whitespace() {
        if let Some(v) = part.strip_prefix("pid=") {
            pid = v.parse().ok();
        } else if let Some(v) = part.strip_prefix("tid=") {
            tid = v.parse().ok();
        }
    }
    Some((pid?, tid?))
}

#[cfg(windows)]
fn avg(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}
