#![forbid(unsafe_code)]
//! Spike S6 multi-mode release performance benchmark harness for `deskr`.

#[cfg(windows)]
mod ci_bench;
#[cfg(windows)]
mod idle_bench;
mod report;
#[cfg(windows)]
mod scene_helper;
#[cfg(all(test, windows))]
mod scene_tests;
#[cfg(windows)]
mod stress_bench;
#[cfg(windows)]
mod widgets_bench;

#[cfg(windows)]
use std::io::{BufRead, BufReader};
#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::process::{Command, Stdio};
#[cfg(windows)]
use std::time::{Duration, Instant};

#[cfg(windows)]
use report::{
    Box1000Report, Cycles100Report, Idle3BoxReport, LaunchReport, S6Report, Widgets4CoreReport,
    median_ms,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliAction {
    RunAll { idle_secs: u64 },
    RunCi,
    ChildLaunchProbe,
    ChildIdle3Box { idle_secs: u64 },
    ChildCycles100,
    ChildBox1000,
    ChildWidgets4Core,
}

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = run_windows_main() {
            eprintln!("s6_spike failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("s6_spike is Windows-only");
    }
}

fn parse_cli_args<I>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = String>,
{
    let mut ci = false;
    let mut idle_secs = 5u64;
    let mut mode: Option<String> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--all" => {}
            "--ci" => ci = true,
            "--soak" => idle_secs = 600,
            "--idle-secs" => {
                let raw = iter.next().ok_or("missing value for --idle-secs")?;
                idle_secs = raw
                    .parse::<u64>()
                    .map_err(|e| format!("invalid --idle-secs '{raw}': {e}"))?;
                if idle_secs == 0 {
                    return Err("--idle-secs must be at least 1".to_owned());
                }
            }
            "--mode" => {
                let val = iter.next().ok_or("missing value for --mode")?;
                mode = Some(val);
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    resolve_action(ci, idle_secs, mode.as_deref())
}

fn resolve_action(ci: bool, idle_secs: u64, mode: Option<&str>) -> Result<CliAction, String> {
    if let Some(m) = mode {
        return match m {
            "launch-probe" => Ok(CliAction::ChildLaunchProbe),
            "idle-3box" => Ok(CliAction::ChildIdle3Box { idle_secs }),
            "cycles-100" => Ok(CliAction::ChildCycles100),
            "box-1000" => Ok(CliAction::ChildBox1000),
            "widgets-4core" => Ok(CliAction::ChildWidgets4Core),
            other => Err(format!("unknown mode '{other}'")),
        };
    }
    if ci {
        Ok(CliAction::RunCi)
    } else {
        Ok(CliAction::RunAll { idle_secs })
    }
}

#[cfg(windows)]
fn run_windows_main() -> Result<(), String> {
    match parse_cli_args(std::env::args().skip(1))? {
        CliAction::ChildLaunchProbe => idle_bench::run_launch_probe(),
        CliAction::ChildIdle3Box { idle_secs } => idle_bench::run_idle_3box(idle_secs),
        CliAction::ChildCycles100 => stress_bench::run_cycles_100(),
        CliAction::ChildBox1000 => stress_bench::run_box_1000(),
        CliAction::ChildWidgets4Core => widgets_bench::run_widgets_4core(),
        CliAction::RunCi => run_ci_coordinator(),
        CliAction::RunAll { idle_secs } => run_live_coordinator(idle_secs),
    }
}

#[cfg(windows)]
fn run_ci_coordinator() -> Result<(), String> {
    use deskr_platform_windows::desktop_window_state::count_deskr_windows_on_current_desktop;

    let ci_micro = ci_bench::run_ci_micro()?;
    let leftover_deskr_windows = count_deskr_windows_on_current_desktop();
    let leftover_temp_dirs = scene_helper::count_leftover_temp_dirs();
    let report = S6Report {
        ci_mode: true,
        launch_probe: None,
        idle_3box: None,
        cycles_100: None,
        box_1000: None,
        widgets_4core: None,
        ci_micro: Some(ci_micro),
        leftover_deskr_windows,
        leftover_temp_dirs,
    };
    emit_report(&report)
}

#[cfg(windows)]
fn run_live_coordinator(idle_secs: u64) -> Result<(), String> {
    use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
    use deskr_platform_windows::desktop_window_state::count_deskr_windows_on_current_desktop;

    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;

    let launch_probe = run_launch_suite(&exe)?;
    let idle_3box = run_idle_suite(&exe, idle_secs)?;
    let cycles_100: Cycles100Report =
        run_child_json(&exe, &["--mode", "cycles-100"], "S6_CYCLES_CHILD=")?;
    let box_1000: Box1000Report =
        run_child_json(&exe, &["--mode", "box-1000"], "S6_BOX1000_CHILD=")?;
    let widgets_4core: Widgets4CoreReport =
        run_child_json(&exe, &["--mode", "widgets-4core"], "S6_WIDGETS_CHILD=")?;

    let leftover_deskr_windows = count_deskr_windows_on_current_desktop();
    let leftover_temp_dirs = scene_helper::count_leftover_temp_dirs();
    let report = S6Report {
        ci_mode: false,
        launch_probe: Some(launch_probe),
        idle_3box: Some(idle_3box),
        cycles_100: Some(cycles_100),
        box_1000: Some(box_1000),
        widgets_4core: Some(widgets_4core),
        ci_micro: None,
        leftover_deskr_windows,
        leftover_temp_dirs,
    };
    emit_report(&report)
}

#[cfg(windows)]
fn emit_report(report: &S6Report) -> Result<(), String> {
    let json = serde_json::to_string(report).map_err(|e| e.to_string())?;
    println!("S6_REPORT_JSON={json}");
    if report.leftover_deskr_windows != 0 || report.leftover_temp_dirs != 0 {
        return Err(format!(
            "leftover cleanup detected: windows={} temp_dirs={}",
            report.leftover_deskr_windows, report.leftover_temp_dirs
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn run_launch_suite(exe: &Path) -> Result<LaunchReport, String> {
    let mut samples = Vec::with_capacity(4);
    for _ in 0..4 {
        samples.push(measure_single_launch(exe)?);
    }
    let cold_launch_ms = samples[0];
    let warm_launch_samples_ms = samples[1..].to_vec();
    let warm_launch_median_ms = median_ms(&warm_launch_samples_ms);
    let warm_launch_max_ms = warm_launch_samples_ms
        .iter()
        .copied()
        .fold(0.0_f64, f64::max);
    Ok(LaunchReport {
        cold_launch_ms,
        warm_launch_samples_ms,
        warm_launch_median_ms,
        warm_launch_max_ms,
    })
}

#[cfg(windows)]
fn measure_single_launch(exe: &Path) -> Result<f64, String> {
    let t0 = Instant::now();
    let mut child = Command::new(exe)
        .args(["--mode", "launch-probe"])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn launch-probe: {e}"))?;
    let stdout = child.stdout.take().ok_or("missing launch-probe stdout")?;
    let mut visible_ms = None;
    for line_res in BufReader::new(stdout).lines() {
        let line = line_res.map_err(|e| e.to_string())?;
        if line.trim() == "S6_FIRST_BOX_VISIBLE" {
            visible_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
            break;
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("launch-probe exited with {status}"));
    }
    visible_ms.ok_or_else(|| "launch-probe did not emit S6_FIRST_BOX_VISIBLE".to_owned())
}

#[cfg(windows)]
fn run_idle_suite(exe: &Path, idle_secs: u64) -> Result<Idle3BoxReport, String> {
    let idle_str = idle_secs.to_string();
    let mut child = Command::new(exe)
        .args(["--mode", "idle-3box", "--idle-secs", &idle_str])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("spawn idle-3box: {e}"))?;
    let stdout = child.stdout.take().ok_or("missing idle-3box stdout")?;
    let mut gpu_samples = Vec::new();
    let mut wakeup_samples = Vec::new();
    let mut pdh_result: Option<Result<(), String>> = None;
    let mut report: Option<Idle3BoxReport> = None;

    for line_res in BufReader::new(stdout).lines() {
        let line = line_res.map_err(|e| e.to_string())?;
        if let Some((pid, tid)) = parse_idle_start(&line) {
            pdh_result = Some(sample_pdh_idle_window(
                pid,
                tid,
                idle_secs,
                &mut gpu_samples,
                &mut wakeup_samples,
            ));
        } else if let Some(raw) = line.strip_prefix("S6_IDLE_CHILD=") {
            let parsed: Idle3BoxReport =
                serde_json::from_str(raw).map_err(|e| format!("parse S6_IDLE_CHILD: {e}"))?;
            report = Some(parsed);
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("idle-3box exited with {status}"));
    }
    pdh_result.ok_or_else(|| "idle-3box never emitted IDLE_START".to_owned())??;
    let mut report = report.ok_or_else(|| "idle-3box produced no S6_IDLE_CHILD".to_owned())?;
    report.gpu_util_pct = checked_avg(&gpu_samples, "PDH GPU")?;
    report.pdh_wakeups_mean_per_sec = checked_avg(&wakeup_samples, "PDH wakeups")?;
    report.pdh_wakeups_steady_per_sec = *wakeup_samples
        .last()
        .ok_or_else(|| "PDH steady wakeups missing".to_owned())?;
    report.pdh_ok = true;
    Ok(report)
}

#[cfg(windows)]
fn sample_pdh_idle_window(
    pid: u32,
    tid: u32,
    idle_secs: u64,
    gpu_samples: &mut Vec<f64>,
    wakeup_samples: &mut Vec<f64>,
) -> Result<(), String> {
    use deskr_platform_windows::process_metrics::{GpuEngineMonitor, ThreadWakeupMonitor};

    let mut gpu_mon = GpuEngineMonitor::for_pid(pid)
        .map_err(|e| format!("PDH GpuEngineMonitor init failed for pid {pid}: {e}"))?;
    let mut wake_mon = ThreadWakeupMonitor::for_thread("s6_spike", tid)
        .map_err(|e| format!("PDH ThreadWakeupMonitor init failed for tid {tid}: {e}"))?;
    let (count, step) = if idle_secs <= 1 {
        (1usize, Duration::from_millis(700))
    } else {
        (
            usize::try_from(idle_secs - 1).unwrap_or(4),
            Duration::from_millis(1000),
        )
    };
    for _ in 0..count {
        std::thread::sleep(step);
        gpu_samples.push(gpu_mon.sample_pct());
        wakeup_samples.push(wake_mon.sample_wakeups_per_sec());
    }
    if gpu_samples.is_empty() || wakeup_samples.is_empty() {
        return Err("PDH idle sampling collected 0 samples".to_owned());
    }
    Ok(())
}

#[cfg(windows)]
fn run_child_json<T: serde::de::DeserializeOwned>(
    exe: &Path,
    args: &[&str],
    prefix: &str,
) -> Result<T, String> {
    let output = Command::new(exe)
        .args(args)
        .output()
        .map_err(|e| format!("run child {args:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "child {args:?} exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(raw) = line.strip_prefix(prefix) {
            return serde_json::from_str(raw).map_err(|e| format!("parse {prefix}: {e}"));
        }
    }
    Err(format!("child {args:?} did not emit {prefix}"))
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
fn checked_avg(xs: &[f64], label: &str) -> Result<f64, String> {
    if xs.is_empty() {
        return Err(format!("{label} collected 0 samples"));
    }
    Ok(xs.iter().sum::<f64>() / xs.len() as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parser_supports_all_modes_and_rejects_bad_flags() {
        assert_eq!(
            parse_cli_args(Vec::<String>::new()),
            Ok(CliAction::RunAll { idle_secs: 5 })
        );
        assert_eq!(parse_cli_args(["--ci".to_owned()]), Ok(CliAction::RunCi));
        assert_eq!(
            parse_cli_args(["--soak".to_owned()]),
            Ok(CliAction::RunAll { idle_secs: 600 })
        );
        assert_eq!(
            parse_cli_args([
                "--mode".to_owned(),
                "idle-3box".to_owned(),
                "--idle-secs".to_owned(),
                "12".to_owned()
            ]),
            Ok(CliAction::ChildIdle3Box { idle_secs: 12 })
        );
        assert!(parse_cli_args(["--idle-secs".to_owned(), "0".to_owned()]).is_err());
        assert!(parse_cli_args(["--unknown".to_owned()]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn checked_avg_rejects_empty_pdh_samples() {
        assert!(checked_avg(&[], "PDH GPU").is_err());
        assert_eq!(checked_avg(&[0.0, 0.5], "PDH GPU"), Ok(0.25));
    }
}
