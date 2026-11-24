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

pub fn p95_index(len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    ((len as u128 * 95).div_ceil(100) as usize)
        .saturating_sub(1)
        .min(len - 1)
}

pub fn summarize(samples: &[f64]) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let p95 = sorted[p95_index(sorted.len())];
    let max = sorted.last().copied().unwrap_or(0.0);
    (mean, p95, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_p95_index_matches_standard_definition() {
        assert_eq!(p95_index(0), 0);
        assert_eq!(p95_index(1), 0);
        assert_eq!(p95_index(60), 56);
        assert_eq!(p95_index(144), 136);
        let expected_max = ((usize::MAX as u128 * 95).div_ceil(100) - 1) as usize;
        assert_eq!(p95_index(usize::MAX), expected_max);

        let s144: Vec<f64> = (0..144).map(|i| i as f64).collect();
        let (_, p95_144, max_144) = summarize(&s144);
        assert!((p95_144 - 136.0).abs() < f64::EPSILON);
        assert!((max_144 - 143.0).abs() < f64::EPSILON);

        let s60: Vec<f64> = (0..60).map(|i| i as f64).collect();
        let (_, p95_60, _) = summarize(&s60);
        assert!((p95_60 - 56.0).abs() < f64::EPSILON);
        assert_eq!(summarize(&[]), (0.0, 0.0, 0.0));
    }
}
