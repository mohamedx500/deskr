//! Unit tests for `xtask::perf_budget`.

use super::*;
use crate::perf_report::{MAX_WIDGETS_PWS_BYTES, Widgets4CoreReport};

fn sample_idle_3box() -> Idle3BoxReport {
    Idle3BoxReport {
        idle_secs: 5,
        anim_frame_mean_ms: 0.45,
        anim_frame_p95_ms: 1.10,
        anim_frame_max_ms: 2.50,
        pws_bytes: 21_000_000,
        pws_mb: 21.0,
        pws_mib: 20.027,
        ws_bytes: 72_000_000,
        ws_mib: 68.66,
        commit_bytes: 66_000_000,
        commit_mib: 62.94,
        idle_cpu_pct: 0.0,
        idle_loop_wakeups: 0,
        idle_loop_wakeups_per_sec: 0.0,
        pdh_wakeups_steady_per_sec: 0.0,
        pdh_wakeups_mean_per_sec: 0.0,
        gpu_util_pct: 0.0,
        pdh_ok: true,
        idle_disk_write_ops: 0,
        idle_disk_write_bytes: 0,
        draw_ok: true,
    }
}

fn sample_live_report() -> FullPerfGateReport {
    FullPerfGateReport {
        deskr_exe_bytes: 260_000,
        deskr_host_cold_ms: 45.0,
        deskr_host_warm_ms: 20.0,
        ci_mode: false,
        s6_report: S6Report {
            ci_mode: false,
            launch_probe: Some(LaunchReport {
                cold_launch_ms: 180.0,
                warm_launch_samples_ms: vec![110.0, 105.0, 115.0],
                warm_launch_median_ms: 110.0,
                warm_launch_max_ms: 115.0,
            }),
            idle_3box: Some(sample_idle_3box()),
            cycles_100: Some(Cycles100Report {
                cycles: 100,
                pws_after_10_bytes: 20_000_000,
                pws_after_10_mib: 19.07,
                pws_after_100_bytes: 20_500_000,
                pws_after_100_mib: 19.55,
                pws_delta_mib: 0.48,
                cycle_mean_ms: 5.2,
                cycle_p95_ms: 7.4,
                cycle_max_ms: 12.1,
                leaked_windows: 0,
            }),
            box_1000: Some(Box1000Report {
                item_count: 1000,
                cache_len: 512,
                cache_bytes: 512 * 48 * 48 * 4,
                cache_evictions: 28,
                min_rendered_tiles: 20,
                total_blank_tiles: 0,
                frame_mean_ms: 0.35,
                frame_p95_ms: 0.85,
                frame_max_ms: 1.80,
                pws_bytes: 25_000_000,
                pws_mb: 25.0,
                pws_mib: 23.84,
            }),
            widgets_4core: Some(Widgets4CoreReport {
                widget_count: 4,
                frame_mean_ms: 0.42,
                frame_p95_ms: 0.95,
                frame_max_ms: 1.75,
                pws_bytes: 34_000_000,
                pws_mb: 34.0,
                pws_mib: 32.425,
                idle_cpu_pct: 0.0,
                idle_disk_write_ops: 0,
                draw_ok: true,
            }),
            ci_micro: None,
            leftover_deskr_windows: 0,
            leftover_temp_dirs: 0,
        },
    }
}

fn sample_ci_report() -> FullPerfGateReport {
    FullPerfGateReport {
        deskr_exe_bytes: 260_000,
        deskr_host_cold_ms: 45.0,
        deskr_host_warm_ms: 20.0,
        ci_mode: true,
        s6_report: S6Report {
            ci_mode: true,
            launch_probe: None,
            idle_3box: None,
            cycles_100: None,
            box_1000: None,
            widgets_4core: None,
            ci_micro: Some(CiMicroReport {
                item_count: 1000,
                frames: 144,
                anim_frame_mean_ms: 0.08,
                anim_frame_p95_ms: 0.19,
                anim_frame_max_ms: 0.42,
                cache_len: 512,
                cache_bytes: 512 * 48 * 48 * 4,
                cache_evictions: 28,
                warp_smoke_ok: true,
                pws_bytes: 16_000_000,
                pws_mb: 16.0,
                pws_mib: 15.26,
            }),
            leftover_deskr_windows: 0,
            leftover_temp_dirs: 0,
        },
    }
}

#[test]
fn valid_live_and_ci_reports_pass() {
    let budgets = PerfBudgets::default();
    assert!(validate_report(&sample_live_report(), &budgets).is_ok());
    assert!(validate_report(&sample_ci_report(), &budgets).is_ok());
}

#[test]
fn rejects_binary_and_launch_regressions() {
    let budgets = PerfBudgets::default();

    let mut r = sample_live_report();
    r.deskr_exe_bytes = MAX_BINARY_BYTES + 1;
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    r.deskr_host_cold_ms = 1000.1;
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    r.deskr_host_warm_ms = 500.1;
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut lp) = r.s6_report.launch_probe {
        lp.cold_launch_ms = 1000.5;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut lp) = r.s6_report.launch_probe {
        lp.warm_launch_max_ms = 501.0;
    }
    assert!(validate_report(&r, &budgets).is_err());
}

#[test]
fn rejects_idle_resource_and_disk_regressions() {
    let budgets = PerfBudgets::default();

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.pws_bytes = MAX_PWS_BYTES + 1;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.idle_cpu_pct = 0.06;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.idle_loop_wakeups_per_sec = 1.01;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.pdh_wakeups_steady_per_sec = 1.01;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.gpu_util_pct = 0.06;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.idle_disk_write_ops = 1;
    }
    assert!(validate_report(&r, &budgets).is_err());
}

#[test]
fn rejects_frame_cycle_box1000_nan_and_leaks() {
    let budgets = PerfBudgets::default();

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.anim_frame_p95_ms = 2.01;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut c) = r.s6_report.cycles_100 {
        c.pws_delta_mib = 2.05;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut c) = r.s6_report.cycles_100 {
        c.leaked_windows = 1;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut b) = r.s6_report.box_1000 {
        b.frame_p95_ms = 2.1;
    }
    assert!(validate_report(&r, &budgets).is_err());

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.01] {
        let mut r = sample_live_report();
        if let Some(ref mut idle) = r.s6_report.idle_3box {
            idle.gpu_util_pct = bad;
        }
        assert!(validate_report(&r, &budgets).is_err());
    }

    let mut r = sample_live_report();
    r.s6_report.leftover_deskr_windows = 1;
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_ci_report();
    r.s6_report.leftover_temp_dirs = 1;
    assert!(validate_report(&r, &budgets).is_err());
}

#[test]
fn rejects_pdh_mean_and_pdh_flag_and_idle_secs_bypasses() {
    let budgets = PerfBudgets::default();

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.pdh_wakeups_mean_per_sec = 42.0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.pdh_ok = false;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.idle_secs = 0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut idle) = r.s6_report.idle_3box {
        idle.pws_bytes = 1;
        idle.pws_mb = 999.0;
    }
    assert!(validate_report(&r, &budgets).is_err());
}

#[test]
fn rejects_launch_sample_cycle_count_ci_mode_and_ci_micro_bypasses() {
    let budgets = PerfBudgets::default();

    let mut r = sample_live_report();
    r.s6_report.ci_mode = true;
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_ci_report();
    r.s6_report.ci_mode = false;
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut lp) = r.s6_report.launch_probe {
        lp.warm_launch_samples_ms.clear();
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut lp) = r.s6_report.launch_probe {
        lp.warm_launch_samples_ms = vec![9999.0];
        lp.warm_launch_max_ms = 190.0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut c) = r.s6_report.cycles_100 {
        c.cycles = 0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_ci_report();
    if let Some(ref mut ci) = r.s6_report.ci_micro {
        ci.item_count = 0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_ci_report();
    if let Some(ref mut ci) = r.s6_report.ci_micro {
        ci.frames = 0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_ci_report();
    if let Some(ref mut ci) = r.s6_report.ci_micro {
        ci.cache_len = 99_999;
    }
    assert!(validate_report(&r, &budgets).is_err());
}

#[test]
fn rejects_box1000_blank_tiles_and_zero_evictions() {
    let budgets = PerfBudgets::default();

    let mut r = sample_live_report();
    if let Some(ref mut b) = r.s6_report.box_1000 {
        b.min_rendered_tiles = 2;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut b) = r.s6_report.box_1000 {
        b.total_blank_tiles = 1;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut b) = r.s6_report.box_1000 {
        b.cache_evictions = 0;
    }
    assert!(validate_report(&r, &budgets).is_err());

    let mut r = sample_live_report();
    if let Some(ref mut w) = r.s6_report.widgets_4core {
        w.pws_bytes = MAX_WIDGETS_PWS_BYTES + 1;
    }
    assert!(validate_report(&r, &budgets).is_err());
}
