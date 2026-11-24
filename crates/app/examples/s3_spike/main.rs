#![forbid(unsafe_code)]
//! Spike S3 release benchmark and OLE drag-and-drop interop harness for `deskr`.

#[cfg(windows)]
mod box_scene;
#[cfg(windows)]
mod fixture;
#[cfg(windows)]
mod icon_bench;
#[cfg(windows)]
mod metrics;
#[cfg(windows)]
mod ole_bench;

fn main() {
    #[cfg(windows)]
    {
        if let Err(err) = run_windows_main() {
            eprintln!("s3_spike failed: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("s3_spike is Windows-only");
    }
}

#[cfg(windows)]
fn run_windows_main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "--mode" {
        return match args[1].as_str() {
            "icon" => icon_bench::run_icon_mode(),
            "ole" => ole_bench::run_ole_mode(),
            other => Err(format!("unknown mode '{other}'")),
        };
    }
    if !args.is_empty() && args.as_slice() != ["--all"] {
        return Err("usage: s3_spike [--all | --mode icon|ole]".to_owned());
    }
    run_orchestrator()
}

#[cfg(windows)]
fn run_orchestrator() -> Result<(), String> {
    use deskr_platform_windows::desktop_attach::ensure_default_desktop_on_current_thread;
    use deskr_platform_windows::desktop_window_state::count_deskr_windows_on_current_desktop;

    let _desk = ensure_default_desktop_on_current_thread().map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    println!("=== Spike S3 Release Benchmark & OLE D&D Harness (WinSta0\\Default) ===");

    let icon_line = run_child_with_pdh(&exe, "icon")?;
    let ole_line = run_child_with_pdh(&exe, "ole")?;
    verify_pass_gates(&icon_line, &ole_line)?;

    let leftover_win = count_deskr_windows_on_current_desktop();
    let leftover_temp = count_leftover_temp_dirs();
    println!("leftover_deskr_windows={leftover_win} leftover_temp_dirs={leftover_temp}");
    if leftover_win != 0 || leftover_temp != 0 {
        return Err(format!(
            "cleanup failed: leftover_deskr_windows={leftover_win}, leftover_temp_dirs={leftover_temp}"
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn run_child_with_pdh(exe: &std::path::Path, mode: &str) -> Result<String, String> {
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
    let mut result_line = String::new();

    for line_res in reader.lines() {
        let line = line_res.map_err(|e| e.to_string())?;
        if let Some((pid, tid)) = parse_idle_start(&line) {
            let mut gpu_mon = GpuEngineMonitor::for_pid(pid).ok();
            let mut wake_mon = ThreadWakeupMonitor::for_thread("s3_spike", tid).ok();
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(1000));
                if let Some(m) = gpu_mon.as_mut() {
                    gpu_samples.push(m.sample_pct());
                }
                if let Some(m) = wake_mon.as_mut() {
                    wakeup_samples.push(m.sample_wakeups_per_sec());
                }
            }
        } else if line.starts_with("S3_") {
            let gpu_avg = avg(&gpu_samples);
            let wake_steady = wakeup_samples.last().copied().unwrap_or(0.0);
            result_line = format!("{line} gpu_util={gpu_avg:.3} pdh_steady_s={wake_steady:.3}");
            println!("{result_line}");
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("child mode '{mode}' exited with {status}"));
    }
    if result_line.is_empty() {
        return Err(format!("child mode '{mode}' produced no S3 result line"));
    }
    Ok(result_line)
}

#[cfg(windows)]
fn verify_pass_gates(icon_line: &str, ole_line: &str) -> Result<(), String> {
    for flag in [
        "premul_ok=true",
        "thumbs_ok=true",
        "rename_ok=true",
        "dpi_ok=true",
        "evict_ok=true",
        "draw_bitmap_ok=true",
    ] {
        if !icon_line.contains(flag) {
            return Err(format!("icon gate missing '{flag}' in: {icon_line}"));
        }
    }
    for flag in [
        "nchittest_ok=true",
        "roundtrip_ok=true",
        "exe_tile_safe=true",
        "leave_ok=true",
        "shell_ok=true",
        "cancel_ok=true",
        "com_zero=true",
    ] {
        if !ole_line.contains(flag) {
            return Err(format!("ole gate missing '{flag}' in: {ole_line}"));
        }
    }
    let async_p95 = parse_f64(icon_line, "async_p95_ms=")?;
    let pws_mb = parse_f64(icon_line, "pws_mb=")?;
    let icon_cpu = parse_f64(icon_line, "idle_cpu_pct=")?;
    let ole_cpu = parse_f64(ole_line, "idle_cpu_pct=")?;
    let icon_gpu = parse_f64(icon_line, "gpu_util=")?;
    let ole_gpu = parse_f64(ole_line, "gpu_util=")?;
    let icon_pdh = parse_f64(icon_line, "pdh_steady_s=")?;
    let ole_pdh = parse_f64(ole_line, "pdh_steady_s=")?;
    let icon_wakeups = parse_u32(icon_line, "wakeups=")?;
    let ole_wakeups = parse_u32(ole_line, "wakeups=")?;
    if !(0.0..=2.0).contains(&async_p95)
        || !(0.0..=30.0).contains(&pws_mb)
        || !(0.0..=0.05).contains(&icon_cpu)
        || !(0.0..=0.05).contains(&ole_cpu)
        || !(0.0..=0.05).contains(&icon_gpu)
        || !(0.0..=0.05).contains(&ole_gpu)
        || !(0.0..=1.0).contains(&icon_pdh)
        || !(0.0..=1.0).contains(&ole_pdh)
        || icon_wakeups > 5
        || ole_wakeups > 5
    {
        return Err(format!(
            "resource budget exceeded: async_p95={async_p95} pws_mb={pws_mb} icon_cpu={icon_cpu} ole_cpu={ole_cpu} icon_gpu={icon_gpu} ole_gpu={ole_gpu} icon_pdh={icon_pdh} ole_pdh={ole_pdh} icon_wakeups={icon_wakeups} ole_wakeups={ole_wakeups}"
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn parse_u32(line: &str, key: &str) -> Result<u32, String> {
    for part in line.split_whitespace() {
        if let Some(v) = part.strip_prefix(key) {
            return v.parse::<u32>().map_err(|e| format!("parse {key}: {e}"));
        }
    }
    Err(format!("missing {key} in: {line}"))
}

#[cfg(windows)]
fn parse_f64(line: &str, key: &str) -> Result<f64, String> {
    for part in line.split_whitespace() {
        if let Some(v) = part.strip_prefix(key) {
            let val = v.parse::<f64>().map_err(|e| format!("parse {key}: {e}"))?;
            if !val.is_finite() {
                return Err(format!("non-finite {key} value: {v}"));
            }
            return Ok(val);
        }
    }
    Err(format!("missing {key} in: {line}"))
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
fn count_leftover_temp_dirs() -> usize {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("deskr_s3_spike_"))
        })
        .count()
}

#[cfg(windows)]
fn avg(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const BASE_ICON: &str = "S3_ICON_RESULT items=60 premul_ok=true thumbs_ok=true rename_ok=true dpi_ok=true evict_ok=true draw_bitmap_ok=true async_p95_ms=1.500 pws_mb=24.000 idle_cpu_pct=0.010 wakeups=0 gpu_util=0.000 pdh_steady_s=0.000";
    const BASE_OLE: &str = "S3_OLE_RESULT nchittest_ok=true roundtrip_ok=true exe_tile_safe=true leave_ok=true shell_ok=true cancel_ok=true com_zero=true idle_cpu_pct=0.010 wakeups=0 gpu_util=0.000 pdh_steady_s=0.000";

    #[test]
    fn verify_pass_gates_rejects_nan_and_inf_metrics() {
        assert!(verify_pass_gates(BASE_ICON, BASE_OLE).is_ok());
        for bad in ["NaN", "inf", "-inf", "-0.1"] {
            let bad_icon = BASE_ICON.replace("async_p95_ms=1.500", &format!("async_p95_ms={bad}"));
            assert!(
                verify_pass_gates(&bad_icon, BASE_OLE).is_err(),
                "expected {bad} in async_p95_ms to fail gate"
            );
            let bad_ole = BASE_OLE.replace("gpu_util=0.000", &format!("gpu_util={bad}"));
            assert!(
                verify_pass_gates(BASE_ICON, &bad_ole).is_err(),
                "expected {bad} in gpu_util to fail gate"
            );
        }
    }
}
