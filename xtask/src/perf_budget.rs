//! Pure-Rust §2/§7 performance budget constants, report schema, and validation logic.

use anyhow::bail;

pub use crate::perf_report::{
    Box1000Report, CiMicroReport, Cycles100Report, FullPerfGateReport, Idle3BoxReport,
    LaunchReport, S6Report,
};

pub const MAX_BINARY_BYTES: u64 = 12_000_000;
pub const MAX_COLD_LAUNCH_MS: f64 = 1000.0;
pub const MAX_WARM_LAUNCH_MS: f64 = 500.0;
/// Phase 1–2 boxes-only private working set target (`30 MB`); Phase 3 target with core widgets on is `50 MB` (`80 MB` ceiling).
pub const MAX_PWS_BYTES: u64 = 30_000_000;
pub const MAX_IDLE_CPU_PCT: f64 = 0.05;
pub const MAX_IDLE_WAKEUPS_PER_SEC: f64 = 1.0;
pub const MAX_IDLE_GPU_PCT: f64 = 0.05;
pub const MAX_IDLE_DISK_WRITE_OPS: u64 = 0;
pub const MAX_FRAME_P95_MS: f64 = 2.0;
pub const MAX_CYCLE_PWS_GROWTH_MIB: f64 = 2.0;
pub const MAX_ICON_CACHE_ENTRIES: usize = 512;
pub const MAX_ICON_CACHE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct PerfBudgets {
    pub max_binary_bytes: u64,
    pub max_cold_launch_ms: f64,
    pub max_warm_launch_ms: f64,
    pub max_pws_bytes: u64,
    pub max_idle_cpu_pct: f64,
    pub max_idle_wakeups_per_sec: f64,
    pub max_idle_gpu_pct: f64,
    pub max_idle_disk_write_ops: u64,
    pub max_frame_p95_ms: f64,
    pub max_cycle_pws_growth_mib: f64,
}

impl Default for PerfBudgets {
    fn default() -> Self {
        Self {
            max_binary_bytes: MAX_BINARY_BYTES,
            max_cold_launch_ms: MAX_COLD_LAUNCH_MS,
            max_warm_launch_ms: MAX_WARM_LAUNCH_MS,
            max_pws_bytes: MAX_PWS_BYTES,
            max_idle_cpu_pct: MAX_IDLE_CPU_PCT,
            max_idle_wakeups_per_sec: MAX_IDLE_WAKEUPS_PER_SEC,
            max_idle_gpu_pct: MAX_IDLE_GPU_PCT,
            max_idle_disk_write_ops: MAX_IDLE_DISK_WRITE_OPS,
            max_frame_p95_ms: MAX_FRAME_P95_MS,
            max_cycle_pws_growth_mib: MAX_CYCLE_PWS_GROWTH_MIB,
        }
    }
}

pub fn validate_report(report: &FullPerfGateReport, budgets: &PerfBudgets) -> anyhow::Result<()> {
    if report.deskr_exe_bytes == 0 || report.deskr_exe_bytes > budgets.max_binary_bytes {
        bail!(
            "deskr.exe size {} bytes outside (0, {}] budget",
            report.deskr_exe_bytes,
            budgets.max_binary_bytes
        );
    }
    check_non_neg("deskr_host_cold_ms", report.deskr_host_cold_ms)?;
    check_non_neg("deskr_host_warm_ms", report.deskr_host_warm_ms)?;
    if report.deskr_host_cold_ms > budgets.max_cold_launch_ms {
        bail!(
            "deskr --host cold launch {:.2} ms exceeds {:.1} ms",
            report.deskr_host_cold_ms,
            budgets.max_cold_launch_ms
        );
    }
    if report.deskr_host_warm_ms > budgets.max_warm_launch_ms {
        bail!(
            "deskr --host warm launch {:.2} ms exceeds {:.1} ms",
            report.deskr_host_warm_ms,
            budgets.max_warm_launch_ms
        );
    }
    if report.s6_report.leftover_deskr_windows != 0 || report.s6_report.leftover_temp_dirs != 0 {
        bail!(
            "cleanup failed: leftover_deskr_windows={}, leftover_temp_dirs={}",
            report.s6_report.leftover_deskr_windows,
            report.s6_report.leftover_temp_dirs
        );
    }
    if report.ci_mode != report.s6_report.ci_mode {
        bail!(
            "ci_mode mismatch: full.ci_mode={} vs s6_report.ci_mode={}",
            report.ci_mode,
            report.s6_report.ci_mode
        );
    }
    if report.ci_mode {
        let Some(ci) = report.s6_report.ci_micro.as_ref() else {
            bail!("ci_mode report missing ci_micro section");
        };
        validate_ci_micro(ci, budgets)
    } else {
        validate_live_report(&report.s6_report, budgets)
    }
}

fn validate_ci_micro(ci: &CiMicroReport, budgets: &PerfBudgets) -> anyhow::Result<()> {
    check_non_neg("ci.anim_frame_mean_ms", ci.anim_frame_mean_ms)?;
    check_non_neg("ci.anim_frame_p95_ms", ci.anim_frame_p95_ms)?;
    check_non_neg("ci.anim_frame_max_ms", ci.anim_frame_max_ms)?;
    check_non_neg("ci.pws_mb", ci.pws_mb)?;
    check_non_neg("ci.pws_mib", ci.pws_mib)?;
    if ci.item_count < 1000 || ci.frames < 144 {
        bail!(
            "ci_micro coverage too small (item_count={}, frames={})",
            ci.item_count,
            ci.frames
        );
    }
    if ci.cache_len == 0
        || ci.cache_len > MAX_ICON_CACHE_ENTRIES
        || ci.cache_bytes > MAX_ICON_CACHE_BYTES
    {
        bail!(
            "ci_micro cache bounds invalid (len={}, bytes={})",
            ci.cache_len,
            ci.cache_bytes
        );
    }
    if !ci.warp_smoke_ok {
        bail!("WARP smoke render failed in --ci mode");
    }
    if ci.anim_frame_p95_ms > budgets.max_frame_p95_ms {
        bail!(
            "CI CPU anim p95 {:.3} ms exceeds {:.1} ms",
            ci.anim_frame_p95_ms,
            budgets.max_frame_p95_ms
        );
    }
    if ci.pws_bytes == 0 || ci.pws_bytes > budgets.max_pws_bytes {
        bail!(
            "CI PWS {} bytes exceeds {} bytes",
            ci.pws_bytes,
            budgets.max_pws_bytes
        );
    }
    check_bytes_mb_consistency("ci.pws", ci.pws_bytes, ci.pws_mb, ci.pws_mib)
}

fn validate_live_report(s6: &S6Report, budgets: &PerfBudgets) -> anyhow::Result<()> {
    let Some(launch) = s6.launch_probe.as_ref() else {
        bail!("live report missing launch_probe");
    };
    let Some(idle) = s6.idle_3box.as_ref() else {
        bail!("live report missing idle_3box");
    };
    let Some(cycles) = s6.cycles_100.as_ref() else {
        bail!("live report missing cycles_100");
    };
    let Some(box1k) = s6.box_1000.as_ref() else {
        bail!("live report missing box_1000");
    };
    validate_launch(launch, budgets)?;
    validate_idle_3box(idle, budgets)?;
    validate_cycles_100(cycles, budgets)?;
    validate_box_1000(box1k, budgets)
}

fn validate_launch(launch: &LaunchReport, budgets: &PerfBudgets) -> anyhow::Result<()> {
    check_non_neg("launch.cold_launch_ms", launch.cold_launch_ms)?;
    check_non_neg("launch.warm_launch_median_ms", launch.warm_launch_median_ms)?;
    check_non_neg("launch.warm_launch_max_ms", launch.warm_launch_max_ms)?;
    if launch.warm_launch_samples_ms.is_empty() {
        bail!("launch_probe warm_launch_samples_ms is empty");
    }
    for &sample in &launch.warm_launch_samples_ms {
        check_non_neg("launch.warm_sample", sample)?;
        if sample > budgets.max_warm_launch_ms {
            bail!(
                "warm launch sample {sample:.2} ms exceeds {:.1} ms",
                budgets.max_warm_launch_ms
            );
        }
        if sample > launch.warm_launch_max_ms + 1e-6 {
            bail!(
                "warm launch sample {sample:.2} ms exceeds reported warm_launch_max_ms {:.2} ms",
                launch.warm_launch_max_ms
            );
        }
    }
    if launch.cold_launch_ms > budgets.max_cold_launch_ms {
        bail!(
            "cold first-box launch {:.2} ms exceeds {:.1} ms",
            launch.cold_launch_ms,
            budgets.max_cold_launch_ms
        );
    }
    if launch.warm_launch_median_ms > budgets.max_warm_launch_ms
        || launch.warm_launch_max_ms > budgets.max_warm_launch_ms
    {
        bail!(
            "warm first-box launch (median={:.2} ms, max={:.2} ms) exceeds {:.1} ms",
            launch.warm_launch_median_ms,
            launch.warm_launch_max_ms,
            budgets.max_warm_launch_ms
        );
    }
    Ok(())
}

fn validate_idle_3box(idle: &Idle3BoxReport, budgets: &PerfBudgets) -> anyhow::Result<()> {
    validate_idle_3box_preconditions(idle)?;
    if idle.anim_frame_p95_ms > budgets.max_frame_p95_ms {
        bail!(
            "idle_3box 144Hz p95 {:.3} ms exceeds {:.1} ms",
            idle.anim_frame_p95_ms,
            budgets.max_frame_p95_ms
        );
    }
    if idle.pws_bytes == 0 || idle.pws_bytes > budgets.max_pws_bytes {
        bail!(
            "idle_3box PWS {} bytes exceeds {} bytes",
            idle.pws_bytes,
            budgets.max_pws_bytes
        );
    }
    if idle.idle_cpu_pct > budgets.max_idle_cpu_pct {
        bail!(
            "idle_3box CPU {:.4}% exceeds {:.2}%",
            idle.idle_cpu_pct,
            budgets.max_idle_cpu_pct
        );
    }
    if idle.idle_loop_wakeups_per_sec > budgets.max_idle_wakeups_per_sec
        || idle.pdh_wakeups_steady_per_sec > budgets.max_idle_wakeups_per_sec
        || idle.pdh_wakeups_mean_per_sec > budgets.max_idle_wakeups_per_sec
    {
        bail!(
            "idle_3box wakeups/s (loop={:.3}/s, pdh_steady={:.3}/s, pdh_mean={:.3}/s) exceeds {:.2}/s",
            idle.idle_loop_wakeups_per_sec,
            idle.pdh_wakeups_steady_per_sec,
            idle.pdh_wakeups_mean_per_sec,
            budgets.max_idle_wakeups_per_sec
        );
    }
    if idle.gpu_util_pct > budgets.max_idle_gpu_pct {
        bail!(
            "idle_3box GPU {:.4}% exceeds {:.2}%",
            idle.gpu_util_pct,
            budgets.max_idle_gpu_pct
        );
    }
    if idle.idle_disk_write_ops > budgets.max_idle_disk_write_ops {
        bail!(
            "idle_3box disk write ops {} exceeds {}",
            idle.idle_disk_write_ops,
            budgets.max_idle_disk_write_ops
        );
    }
    Ok(())
}

fn validate_idle_3box_preconditions(idle: &Idle3BoxReport) -> anyhow::Result<()> {
    validate_idle_3box_finiteness(idle)?;
    if idle.idle_secs < 1 {
        bail!("idle_3box idle_secs {} < 1", idle.idle_secs);
    }
    if !idle.draw_ok {
        bail!("idle_3box draw_ok is false");
    }
    if !idle.pdh_ok {
        bail!("idle_3box pdh_ok is false");
    }
    check_bytes_mb_consistency("idle.pws", idle.pws_bytes, idle.pws_mb, idle.pws_mib)
}

fn validate_idle_3box_finiteness(idle: &Idle3BoxReport) -> anyhow::Result<()> {
    for (name, val) in [
        ("idle.anim_frame_mean_ms", idle.anim_frame_mean_ms),
        ("idle.anim_frame_p95_ms", idle.anim_frame_p95_ms),
        ("idle.anim_frame_max_ms", idle.anim_frame_max_ms),
        ("idle.pws_mb", idle.pws_mb),
        ("idle.pws_mib", idle.pws_mib),
        ("idle.ws_mib", idle.ws_mib),
        ("idle.commit_mib", idle.commit_mib),
        ("idle.idle_cpu_pct", idle.idle_cpu_pct),
        (
            "idle.idle_loop_wakeups_per_sec",
            idle.idle_loop_wakeups_per_sec,
        ),
        (
            "idle.pdh_wakeups_steady_per_sec",
            idle.pdh_wakeups_steady_per_sec,
        ),
        (
            "idle.pdh_wakeups_mean_per_sec",
            idle.pdh_wakeups_mean_per_sec,
        ),
        ("idle.gpu_util_pct", idle.gpu_util_pct),
    ] {
        check_non_neg(name, val)?;
    }
    Ok(())
}

fn validate_cycles_100(cycles: &Cycles100Report, budgets: &PerfBudgets) -> anyhow::Result<()> {
    check_non_neg("cycles.pws_after_10_mib", cycles.pws_after_10_mib)?;
    check_non_neg("cycles.pws_after_100_mib", cycles.pws_after_100_mib)?;
    check_non_neg("cycles.cycle_mean_ms", cycles.cycle_mean_ms)?;
    check_non_neg("cycles.cycle_p95_ms", cycles.cycle_p95_ms)?;
    check_non_neg("cycles.cycle_max_ms", cycles.cycle_max_ms)?;
    if cycles.cycles < 100 {
        bail!("cycles_100 cycles {} < 100", cycles.cycles);
    }
    if !cycles.pws_delta_mib.is_finite() {
        bail!("non-finite cycles.pws_delta_mib");
    }
    if cycles.leaked_windows != 0 {
        bail!("cycles_100 leaked {} windows", cycles.leaked_windows);
    }
    if cycles.pws_after_100_bytes == 0 || cycles.pws_after_100_bytes > budgets.max_pws_bytes {
        bail!(
            "cycles_100 PWS {} bytes exceeds {} bytes",
            cycles.pws_after_100_bytes,
            budgets.max_pws_bytes
        );
    }
    if cycles.pws_delta_mib > budgets.max_cycle_pws_growth_mib {
        bail!(
            "cycles_100 PWS delta {:.3} MiB exceeds {:.1} MiB",
            cycles.pws_delta_mib,
            budgets.max_cycle_pws_growth_mib
        );
    }
    Ok(())
}

fn validate_box_1000(box1k: &Box1000Report, budgets: &PerfBudgets) -> anyhow::Result<()> {
    check_non_neg("box1k.frame_mean_ms", box1k.frame_mean_ms)?;
    check_non_neg("box1k.frame_p95_ms", box1k.frame_p95_ms)?;
    check_non_neg("box1k.frame_max_ms", box1k.frame_max_ms)?;
    check_non_neg("box1k.pws_mb", box1k.pws_mb)?;
    check_non_neg("box1k.pws_mib", box1k.pws_mib)?;
    if box1k.item_count != 1000 {
        bail!("box_1000 item_count {} != 1000", box1k.item_count);
    }
    if box1k.cache_len == 0
        || box1k.cache_len > MAX_ICON_CACHE_ENTRIES
        || box1k.cache_bytes > MAX_ICON_CACHE_BYTES
    {
        bail!(
            "box_1000 cache bounds invalid (len={}, bytes={})",
            box1k.cache_len,
            box1k.cache_bytes
        );
    }
    if box1k.cache_evictions == 0 {
        bail!("box_1000 cache_evictions == 0 (LRU eviction not exercised)");
    }
    if box1k.min_rendered_tiles != 20 || box1k.total_blank_tiles != 0 {
        bail!(
            "box_1000 rendered blank viewport tiles (min_rendered_tiles={}, total_blank_tiles={})",
            box1k.min_rendered_tiles,
            box1k.total_blank_tiles
        );
    }
    if box1k.frame_p95_ms > budgets.max_frame_p95_ms {
        bail!(
            "box_1000 p95 {:.3} ms exceeds {:.1} ms",
            box1k.frame_p95_ms,
            budgets.max_frame_p95_ms
        );
    }
    if box1k.pws_bytes == 0 || box1k.pws_bytes > budgets.max_pws_bytes {
        bail!(
            "box_1000 PWS {} bytes exceeds {} bytes",
            box1k.pws_bytes,
            budgets.max_pws_bytes
        );
    }
    check_bytes_mb_consistency("box1k.pws", box1k.pws_bytes, box1k.pws_mb, box1k.pws_mib)
}

fn check_bytes_mb_consistency(name: &str, bytes: u64, mb: f64, mib: f64) -> anyhow::Result<()> {
    let expected_mb = bytes as f64 / 1_000_000.0;
    let expected_mib = bytes as f64 / (1024.0 * 1024.0);
    if (mb - expected_mb).abs() > 0.05 || (mib - expected_mib).abs() > 0.05 {
        bail!(
            "{name} unit mismatch: bytes={bytes} vs mb={mb:.3} (expected {expected_mb:.3}), mib={mib:.3} (expected {expected_mib:.3})"
        );
    }
    Ok(())
}

fn check_non_neg(name: &str, value: f64) -> anyhow::Result<()> {
    if !value.is_finite() || value < 0.0 {
        bail!("invalid metric '{name}': {value}");
    }
    Ok(())
}

#[cfg(test)]
#[path = "perf_budget_tests.rs"]
mod tests;
