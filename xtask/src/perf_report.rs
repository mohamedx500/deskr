//! Serde report schemas exchanged between `s6_spike` and `xtask perf-gate`.

use serde::{Deserialize, Serialize};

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
