//! Shared idle CPU / memory / percentile helpers for `s3_spike`.

use std::io::Write;
use std::time::{Duration, Instant};

use deskr_platform_windows::desktop_window::pump_pending_messages;
use deskr_platform_windows::desktop_window_state::{
    current_os_thread_id, wait_idle_pumping_messages,
};
use deskr_platform_windows::process_metrics::{
    sample_current_process_cpu_100ns, sample_current_process_metrics,
};

pub fn run_idle_measurement() -> Result<(f64, u32, f64, f64, f64), String> {
    pump_pending_messages();
    let pid = std::process::id();
    let tid = current_os_thread_id();
    println!("IDLE_START pid={pid} tid={tid}");
    let _ = std::io::stdout().flush();

    let t0 = Instant::now();
    let cpu0 = sample_current_process_cpu_100ns().map_err(|e| e.to_string())?;
    let wakeups = wait_idle_pumping_messages(Duration::from_secs(5));
    let cpu1 = sample_current_process_cpu_100ns().map_err(|e| e.to_string())?;
    let elapsed_100ns = t0.elapsed().as_secs_f64() * 10_000_000.0;
    let delta_cpu = cpu1.saturating_sub(cpu0) as f64;
    let mem = sample_current_process_metrics().map_err(|e| e.to_string())?;
    let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get) as f64;
    let cpu_pct = if elapsed_100ns > 0.0 {
        (delta_cpu / (elapsed_100ns * cpus)) * 100.0
    } else {
        0.0
    };
    let mib = 1024.0 * 1024.0;
    Ok((
        cpu_pct,
        wakeups,
        mem.private_working_set_bytes as f64 / mib,
        mem.working_set_bytes as f64 / mib,
        mem.commit_bytes as f64 / mib,
    ))
}

pub fn summarize(samples: &[f64]) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let p95_idx = ((sorted.len() as f64) * 0.95).ceil() as usize;
    let p95 = sorted[p95_idx.min(sorted.len() - 1)];
    let max = sorted.last().copied().unwrap_or(0.0);
    (mean, p95, max)
}
