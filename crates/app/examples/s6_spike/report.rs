//! Report schemas, nearest-rank percentile math, and unit tests for `s6_spike`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct TimingSummary {
    pub(crate) mean_ms: f64,
    pub(crate) p95_ms: f64,
    pub(crate) max_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct LaunchReport {
    pub(crate) cold_launch_ms: f64,
    pub(crate) warm_launch_samples_ms: Vec<f64>,
    pub(crate) warm_launch_median_ms: f64,
    pub(crate) warm_launch_max_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Idle3BoxReport {
    pub(crate) idle_secs: u64,
    pub(crate) anim_frame_mean_ms: f64,
    pub(crate) anim_frame_p95_ms: f64,
    pub(crate) anim_frame_max_ms: f64,
    pub(crate) pws_bytes: u64,
    pub(crate) pws_mb: f64,
    pub(crate) pws_mib: f64,
    pub(crate) ws_bytes: u64,
    pub(crate) ws_mib: f64,
    pub(crate) commit_bytes: u64,
    pub(crate) commit_mib: f64,
    pub(crate) idle_cpu_pct: f64,
    pub(crate) idle_loop_wakeups: u32,
    pub(crate) idle_loop_wakeups_per_sec: f64,
    pub(crate) pdh_wakeups_steady_per_sec: f64,
    pub(crate) pdh_wakeups_mean_per_sec: f64,
    pub(crate) gpu_util_pct: f64,
    pub(crate) pdh_ok: bool,
    pub(crate) idle_disk_write_ops: u64,
    pub(crate) idle_disk_write_bytes: u64,
    pub(crate) draw_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Cycles100Report {
    pub(crate) cycles: u32,
    pub(crate) pws_after_10_bytes: u64,
    pub(crate) pws_after_10_mib: f64,
    pub(crate) pws_after_100_bytes: u64,
    pub(crate) pws_after_100_mib: f64,
    pub(crate) pws_delta_mib: f64,
    pub(crate) cycle_mean_ms: f64,
    pub(crate) cycle_p95_ms: f64,
    pub(crate) cycle_max_ms: f64,
    pub(crate) leaked_windows: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Box1000Report {
    pub(crate) item_count: usize,
    pub(crate) cache_len: usize,
    pub(crate) cache_bytes: usize,
    pub(crate) cache_evictions: u64,
    pub(crate) min_rendered_tiles: usize,
    pub(crate) total_blank_tiles: usize,
    pub(crate) frame_mean_ms: f64,
    pub(crate) frame_p95_ms: f64,
    pub(crate) frame_max_ms: f64,
    pub(crate) pws_bytes: u64,
    pub(crate) pws_mb: f64,
    pub(crate) pws_mib: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Widgets4CoreReport {
    pub(crate) widget_count: usize,
    pub(crate) frame_mean_ms: f64,
    pub(crate) frame_p95_ms: f64,
    pub(crate) frame_max_ms: f64,
    pub(crate) pws_bytes: u64,
    pub(crate) pws_mb: f64,
    pub(crate) pws_mib: f64,
    pub(crate) idle_cpu_pct: f64,
    pub(crate) idle_disk_write_ops: u64,
    pub(crate) draw_ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct CiMicroReport {
    pub(crate) item_count: usize,
    pub(crate) frames: usize,
    pub(crate) anim_frame_mean_ms: f64,
    pub(crate) anim_frame_p95_ms: f64,
    pub(crate) anim_frame_max_ms: f64,
    pub(crate) cache_len: usize,
    pub(crate) cache_bytes: usize,
    pub(crate) cache_evictions: u64,
    pub(crate) warp_smoke_ok: bool,
    pub(crate) pws_bytes: u64,
    pub(crate) pws_mb: f64,
    pub(crate) pws_mib: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct S6Report {
    pub(crate) ci_mode: bool,
    pub(crate) launch_probe: Option<LaunchReport>,
    pub(crate) idle_3box: Option<Idle3BoxReport>,
    pub(crate) cycles_100: Option<Cycles100Report>,
    pub(crate) box_1000: Option<Box1000Report>,
    #[serde(default)]
    pub(crate) widgets_4core: Option<Widgets4CoreReport>,
    pub(crate) ci_micro: Option<CiMicroReport>,
    pub(crate) leftover_deskr_windows: usize,
    pub(crate) leftover_temp_dirs: usize,
}

#[cfg(any(windows, test))]
pub(crate) fn p95_index(len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    ((len as u128 * 95).div_ceil(100) as usize)
        .saturating_sub(1)
        .min(len - 1)
}

#[cfg(any(windows, test))]
pub(crate) fn summarize_ms(samples: &[f64]) -> TimingSummary {
    if samples.is_empty() {
        return TimingSummary {
            mean_ms: 0.0,
            p95_ms: 0.0,
            max_ms: 0.0,
        };
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mean_ms = sorted.iter().sum::<f64>() / sorted.len() as f64;
    let p95_ms = sorted[p95_index(sorted.len())];
    let max_ms = sorted.last().copied().unwrap_or(0.0);
    TimingSummary {
        mean_ms,
        p95_ms,
        max_ms,
    }
}

#[cfg(any(windows, test))]
pub(crate) fn median_ms(samples: &[f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    } else {
        sorted[mid]
    }
}

#[cfg(any(windows, test))]
pub(crate) fn bytes_to_mb(bytes: u64) -> f64 {
    bytes as f64 / 1_000_000.0
}

#[cfg(any(windows, test))]
pub(crate) fn bytes_to_mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_p95_and_median_work_across_edge_cases() {
        assert_eq!(p95_index(0), 0);
        assert_eq!(p95_index(1), 0);
        assert_eq!(p95_index(60), 56);
        assert_eq!(p95_index(144), 136);
        assert_eq!(p95_index(288), 273);

        let s288: Vec<f64> = (0..288).map(|i| i as f64).collect();
        let summary = summarize_ms(&s288);
        assert!((summary.p95_ms - 273.0).abs() < f64::EPSILON);
        assert!((summary.max_ms - 287.0).abs() < f64::EPSILON);

        assert!((median_ms(&[]) - 0.0).abs() < f64::EPSILON);
        assert!((median_ms(&[10.0, 30.0, 20.0]) - 20.0).abs() < f64::EPSILON);
        assert!((median_ms(&[10.0, 40.0, 20.0, 30.0]) - 25.0).abs() < f64::EPSILON);
    }

    #[test]
    fn s6_report_round_trips_through_serde_json() {
        let report = S6Report {
            ci_mode: true,
            launch_probe: None,
            idle_3box: None,
            cycles_100: None,
            box_1000: None,
            widgets_4core: None,
            ci_micro: Some(CiMicroReport {
                item_count: 1000,
                frames: 144,
                anim_frame_mean_ms: 0.12,
                anim_frame_p95_ms: 0.25,
                anim_frame_max_ms: 0.45,
                cache_len: 512,
                cache_bytes: 512 * 48 * 48 * 4,
                cache_evictions: 28,
                warp_smoke_ok: true,
                pws_bytes: 12_000_000,
                pws_mb: bytes_to_mb(12_000_000),
                pws_mib: bytes_to_mib(12_000_000),
            }),
            leftover_deskr_windows: 0,
            leftover_temp_dirs: 0,
        };
        let encoded = match serde_json::to_string(&report) {
            Ok(json) => json,
            Err(err) => panic!("serialize S6Report failed: {err}"),
        };
        let decoded: S6Report = match serde_json::from_str(&encoded) {
            Ok(val) => val,
            Err(err) => panic!("deserialize S6Report failed: {err}"),
        };
        assert_eq!(decoded, report);
    }
}
