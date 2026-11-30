//! Serde report schemas and widget budget validation shared between `s6_spike` and `xtask perf-gate`.

use anyhow::bail;
use serde::{Deserialize, Serialize};

/// Phase 3–4 steady-state PWS target with 3 boxes + all 4 core widgets active (`50 MB`; `80 MB` ceiling).
pub const MAX_WIDGETS_PWS_BYTES: u64 = 50_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LaunchReport {
    pub cold_launch_ms: f64,
    pub warm_launch_samples_ms: Vec<f64>,
    pub warm_launch_median_ms: f64,
    pub warm_launch_max_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Idle3BoxReport {
    pub idle_secs: u64,
    pub anim_frame_mean_ms: f64,
    pub anim_frame_p95_ms: f64,
    pub anim_frame_max_ms: f64,
    pub pws_bytes: u64,
    pub pws_mb: f64,
    pub pws_mib: f64,
    pub ws_bytes: u64,
    pub ws_mib: f64,
    pub commit_bytes: u64,
    pub commit_mib: f64,
    pub idle_cpu_pct: f64,
    pub idle_loop_wakeups: u32,
    pub idle_loop_wakeups_per_sec: f64,
    pub pdh_wakeups_steady_per_sec: f64,
    pub pdh_wakeups_mean_per_sec: f64,
    pub gpu_util_pct: f64,
    pub pdh_ok: bool,
    pub idle_disk_write_ops: u64,
    pub idle_disk_write_bytes: u64,
    pub draw_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Cycles100Report {
    pub cycles: u32,
    pub pws_after_10_bytes: u64,
    pub pws_after_10_mib: f64,
    pub pws_after_100_bytes: u64,
    pub pws_after_100_mib: f64,
    pub pws_delta_mib: f64,
    pub cycle_mean_ms: f64,
    pub cycle_p95_ms: f64,
    pub cycle_max_ms: f64,
    pub leaked_windows: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Box1000Report {
    pub item_count: usize,
    pub cache_len: usize,
    pub cache_bytes: usize,
    pub cache_evictions: u64,
    pub min_rendered_tiles: usize,
    pub total_blank_tiles: usize,
    pub frame_mean_ms: f64,
    pub frame_p95_ms: f64,
    pub frame_max_ms: f64,
    pub pws_bytes: u64,
    pub pws_mb: f64,
    pub pws_mib: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Widgets4CoreReport {
    pub widget_count: usize,
    pub frame_mean_ms: f64,
    pub frame_p95_ms: f64,
    pub frame_max_ms: f64,
    pub pws_bytes: u64,
    pub pws_mb: f64,
    pub pws_mib: f64,
    pub idle_cpu_pct: f64,
    pub idle_disk_write_ops: u64,
    pub draw_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CiMicroReport {
    pub item_count: usize,
    pub frames: usize,
    pub anim_frame_mean_ms: f64,
    pub anim_frame_p95_ms: f64,
    pub anim_frame_max_ms: f64,
    pub cache_len: usize,
    pub cache_bytes: usize,
    pub cache_evictions: u64,
    pub warp_smoke_ok: bool,
    pub pws_bytes: u64,
    pub pws_mb: f64,
    pub pws_mib: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct S6Report {
    pub ci_mode: bool,
    pub launch_probe: Option<LaunchReport>,
    pub idle_3box: Option<Idle3BoxReport>,
    pub cycles_100: Option<Cycles100Report>,
    pub box_1000: Option<Box1000Report>,
    #[serde(default)]
    pub widgets_4core: Option<Widgets4CoreReport>,
    pub ci_micro: Option<CiMicroReport>,
    pub leftover_deskr_windows: usize,
    pub leftover_temp_dirs: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FullPerfGateReport {
    pub deskr_exe_bytes: u64,
    pub deskr_host_cold_ms: f64,
    pub deskr_host_warm_ms: f64,
    pub ci_mode: bool,
    pub s6_report: S6Report,
}

pub(crate) fn check_bytes_mb_consistency(
    name: &str,
    bytes: u64,
    mb: f64,
    mib: f64,
) -> anyhow::Result<()> {
    let expected_mb = bytes as f64 / 1_000_000.0;
    let expected_mib = bytes as f64 / (1024.0 * 1024.0);
    if (mb - expected_mb).abs() > 0.05 || (mib - expected_mib).abs() > 0.05 {
        bail!(
            "{name} unit mismatch: bytes={bytes} vs mb={mb:.3} (expected {expected_mb:.3}), mib={mib:.3} (expected {expected_mib:.3})"
        );
    }
    Ok(())
}

pub(crate) fn check_non_neg(name: &str, value: f64) -> anyhow::Result<()> {
    if !value.is_finite() || value < 0.0 {
        bail!("invalid metric '{name}': {value}");
    }
    Ok(())
}

pub(crate) fn validate_widgets_4core(
    w: Option<&Widgets4CoreReport>,
    max_frame_p95_ms: f64,
    max_idle_cpu_pct: f64,
    max_idle_disk_write_ops: u64,
) -> anyhow::Result<()> {
    let Some(w) = w else {
        return Ok(());
    };
    for (name, val) in [
        ("widgets.frame_mean_ms", w.frame_mean_ms),
        ("widgets.frame_p95_ms", w.frame_p95_ms),
        ("widgets.frame_max_ms", w.frame_max_ms),
        ("widgets.pws_mb", w.pws_mb),
        ("widgets.pws_mib", w.pws_mib),
        ("widgets.idle_cpu_pct", w.idle_cpu_pct),
    ] {
        check_non_neg(name, val)?;
    }
    if w.widget_count != 4 || !w.draw_ok {
        bail!(
            "widgets_4core invalid (count={}, draw_ok={})",
            w.widget_count,
            w.draw_ok
        );
    }
    if w.frame_p95_ms > max_frame_p95_ms {
        bail!(
            "widgets_4core p95 {:.3} ms exceeds {:.1} ms",
            w.frame_p95_ms,
            max_frame_p95_ms
        );
    }
    if w.pws_bytes == 0 || w.pws_bytes > MAX_WIDGETS_PWS_BYTES {
        bail!(
            "widgets_4core PWS {} bytes exceeds {} bytes",
            w.pws_bytes,
            MAX_WIDGETS_PWS_BYTES
        );
    }
    if w.idle_cpu_pct > max_idle_cpu_pct || w.idle_disk_write_ops > max_idle_disk_write_ops {
        bail!(
            "widgets_4core idle CPU/disk exceeded ({:.4}%, {} ops)",
            w.idle_cpu_pct,
            w.idle_disk_write_ops
        );
    }
    check_bytes_mb_consistency("widgets.pws", w.pws_bytes, w.pws_mb, w.pws_mib)
}
