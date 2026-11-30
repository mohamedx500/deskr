//! `cargo xtask perf-gate` orchestration and honest §2/§7 release budget verification.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, bail};
use serde::Deserialize;

use crate::perf_budget::{FullPerfGateReport, PerfBudgets, S6Report, validate_report};

#[derive(Deserialize)]
struct TargetMetadata {
    target_directory: PathBuf,
}

struct CliOptions {
    ci_mode: bool,
    idle_secs: u64,
    json_out: Option<PathBuf>,
}

struct TempScratchDir {
    path: PathBuf,
}

impl TempScratchDir {
    fn new(prefix: &str) -> anyhow::Result<Self> {
        let path = std::env::temp_dir().join(format!("{prefix}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)
            .with_context(|| format!("create scratch dir {}", path.display()))?;
        Ok(Self { path })
    }
}

impl Drop for TempScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Builds `deskr` and `s6_spike` in release mode, runs probes, and enforces §2/§7 budgets.
pub fn execute(args: &[String]) -> anyhow::Result<()> {
    let opts = parse_args(args)?;
    build_release_targets()?;

    let target_dir = resolve_target_dir()?;
    let deskr_bin = target_dir.join("release").join(exe_name("deskr"));
    let s6_bin = target_dir
        .join("release")
        .join("examples")
        .join(exe_name("s6_spike"));

    let deskr_exe_bytes = std::fs::metadata(&deskr_bin)
        .with_context(|| format!("failed to stat {}", deskr_bin.display()))?
        .len();
    let (deskr_host_cold_ms, deskr_host_warm_ms) = probe_deskr_binary(&deskr_bin)?;
    let s6_report = run_s6_spike(&s6_bin, opts.ci_mode, opts.idle_secs)?;

    let full = FullPerfGateReport {
        deskr_exe_bytes,
        deskr_host_cold_ms,
        deskr_host_warm_ms,
        ci_mode: opts.ci_mode,
        s6_report,
    };
    validate_report(&full, &PerfBudgets::default())?;
    print_summary(&full, &deskr_bin);

    if let Some(json_path) = opts.json_out {
        let pretty = serde_json::to_string_pretty(&full)?;
        std::fs::write(&json_path, pretty)
            .with_context(|| format!("write JSON report to {}", json_path.display()))?;
    }
    Ok(())
}

fn parse_args(args: &[String]) -> anyhow::Result<CliOptions> {
    let mut ci_mode = false;
    let mut idle_secs = 5u64;
    let mut json_out = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--ci" => ci_mode = true,
            "--soak" => idle_secs = 600,
            "--idle-secs" => {
                let raw = iter.next().context("missing value for --idle-secs")?;
                idle_secs = raw
                    .parse::<u64>()
                    .with_context(|| format!("invalid --idle-secs '{raw}'"))?;
                if idle_secs == 0 {
                    bail!("--idle-secs must be >= 1");
                }
            }
            "--json" => {
                let raw = iter.next().context("missing value for --json")?;
                json_out = Some(PathBuf::from(raw));
            }
            other => bail!("unknown perf-gate flag '{other}'"),
        }
    }
    Ok(CliOptions {
        ci_mode,
        idle_secs,
        json_out,
    })
}

fn build_release_targets() -> anyhow::Result<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    for args in [
        ["build", "--release", "-p", "deskr", "--locked"].as_slice(),
        [
            "build",
            "--release",
            "-p",
            "deskr",
            "--example",
            "s6_spike",
            "--locked",
        ]
        .as_slice(),
    ] {
        let status = Command::new(&cargo)
            .args(args)
            .status()
            .with_context(|| format!("failed to invoke cargo {args:?}"))?;
        if !status.success() {
            bail!("cargo {args:?} failed with status {status}");
        }
    }
    Ok(())
}

fn resolve_target_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let output = Command::new(cargo)
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .context("failed to query cargo metadata")?;
    if !output.status.success() {
        bail!("cargo metadata failed with status {}", output.status);
    }
    let parsed: TargetMetadata =
        serde_json::from_slice(&output.stdout).context("invalid cargo metadata JSON")?;
    Ok(parsed.target_directory)
}

fn exe_name(stem: &str) -> String {
    if cfg!(windows) {
        format!("{stem}.exe")
    } else {
        stem.to_owned()
    }
}

fn probe_deskr_binary(deskr_bin: &Path) -> anyhow::Result<(f64, f64)> {
    let scratch = TempScratchDir::new("deskr_perf_gate")?;
    let journal = scratch.path.join("journal.json");

    for flag in ["--version", "--help"] {
        let out = Command::new(deskr_bin)
            .arg(flag)
            .output()
            .with_context(|| format!("run deskr {flag}"))?;
        if !out.status.success() {
            bail!("deskr {flag} failed with status {}", out.status);
        }
    }

    let mut samples = Vec::with_capacity(4);
    for _ in 0..4 {
        let t0 = Instant::now();
        let out = Command::new(deskr_bin)
            .args(["--host", "--dry-run"])
            .env("DESKR_JOURNAL_PATH", &journal)
            .output()
            .context("run deskr --host --dry-run")?;
        if !out.status.success() {
            bail!(
                "deskr --host failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
        }
        samples.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let cold = samples[0];
    let mut warm = samples[1..].to_vec();
    warm.sort_by(f64::total_cmp);
    Ok((cold, warm[warm.len() / 2]))
}

fn run_s6_spike(s6_bin: &Path, ci_mode: bool, idle_secs: u64) -> anyhow::Result<S6Report> {
    let mut cmd = Command::new(s6_bin);
    if ci_mode {
        cmd.arg("--ci");
    } else {
        cmd.args(["--all", "--idle-secs", &idle_secs.to_string()]);
    }
    let output = cmd
        .output()
        .with_context(|| format!("failed to run {}", s6_bin.display()))?;
    if !output.status.success() {
        bail!(
            "s6_spike failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        if let Some(raw) = line.strip_prefix("S6_REPORT_JSON=") {
            return serde_json::from_str(raw).context("parse S6_REPORT_JSON");
        }
    }
    bail!("s6_spike did not emit S6_REPORT_JSON")
}

fn print_summary(full: &FullPerfGateReport, deskr_bin: &Path) {
    let bytes = full.deskr_exe_bytes;
    let mb = bytes as f64 / 1_000_000.0;
    let mib = bytes as f64 / (1024.0 * 1024.0);
    println!("=== deskr perf-gate Summary (ci={}) ===", full.ci_mode);
    println!(
        "binary_size: {} = {bytes} bytes ({mb:.3} MB / {mib:.3} MiB; max 12.000 MB / 11.444 MiB)",
        deskr_bin.display()
    );
    println!(
        "deskr_host_stub: cold={:.2} ms (<= 1000.0), warm_median={:.2} ms (<= 500.0)",
        full.deskr_host_cold_ms, full.deskr_host_warm_ms
    );
    if full.ci_mode {
        print_ci_summary(&full.s6_report);
    } else {
        print_live_summary(&full.s6_report);
    }
    println!(
        "cleanup: leftover_deskr_windows={} leftover_temp_dirs={}",
        full.s6_report.leftover_deskr_windows, full.s6_report.leftover_temp_dirs
    );
    println!("perf-gate status: PASS");
}

fn print_ci_summary(s6: &S6Report) {
    if let Some(ci) = s6.ci_micro.as_ref() {
        println!(
            "ci_micro: items={} frames={} anim_mean={:.3} ms anim_p95={:.3} ms anim_max={:.3} ms cache={}/{} evictions={} warp_smoke_ok={} pws={} B ({:.3} MB / {:.3} MiB)",
            ci.item_count,
            ci.frames,
            ci.anim_frame_mean_ms,
            ci.anim_frame_p95_ms,
            ci.anim_frame_max_ms,
            ci.cache_len,
            512,
            ci.cache_evictions,
            ci.warp_smoke_ok,
            ci.pws_bytes,
            ci.pws_mb,
            ci.pws_mib
        );
    }
    println!("launch_probe (WinSta0\\Default DComp): SKIPPED (--ci)");
    println!("idle_3box (WinSta0\\Default PDH GPU/CPU/IO): SKIPPED (--ci)");
    println!("cycles_100 (WinSta0\\Default DComp): SKIPPED (--ci)");
    println!("box_1000 (WinSta0\\Default DComp): SKIPPED (--ci)");
}

fn print_live_summary(s6: &S6Report) {
    if let Some(lp) = s6.launch_probe.as_ref() {
        println!(
            "launch_probe: cold={:.2} ms (<= 1000.0), warm_median={:.2} ms, warm_max={:.2} ms (<= 500.0)",
            lp.cold_launch_ms, lp.warm_launch_median_ms, lp.warm_launch_max_ms
        );
    }
    if let Some(idle) = s6.idle_3box.as_ref() {
        print_idle_summary(idle);
    }
    if let Some(c) = s6.cycles_100.as_ref() {
        println!(
            "cycles_100: pws_10={:.3} MiB pws_100={:.3} MiB delta={:+.3} MiB (<= 2.0) mean={:.2} ms p95={:.2} ms leaked_windows={}",
            c.pws_after_10_mib,
            c.pws_after_100_mib,
            c.pws_delta_mib,
            c.cycle_mean_ms,
            c.cycle_p95_ms,
            c.leaked_windows
        );
    }
    if let Some(b) = s6.box_1000.as_ref() {
        println!(
            "box_1000: items={} cache_len={} cache_bytes={} evictions={} min_tiles={}/20 blank_tiles={} mean={:.3} ms p95={:.3} ms (<= 2.0) max={:.3} ms pws={} B ({:.3} MB / {:.3} MiB)",
            b.item_count,
            b.cache_len,
            b.cache_bytes,
            b.cache_evictions,
            b.min_rendered_tiles,
            b.total_blank_tiles,
            b.frame_mean_ms,
            b.frame_p95_ms,
            b.frame_max_ms,
            b.pws_bytes,
            b.pws_mb,
            b.pws_mib
        );
    }
    if let Some(w) = s6.widgets_4core.as_ref() {
        println!(
            "widgets_4core: count={} mean={:.3} ms p95={:.3} ms (<= 2.0) max={:.3} ms pws={} B ({:.3} MB / {:.3} MiB <= 50.0 MB) idle_cpu={:.4}% disk_write_ops={} draw_ok={}",
            w.widget_count,
            w.frame_mean_ms,
            w.frame_p95_ms,
            w.frame_max_ms,
            w.pws_bytes,
            w.pws_mb,
            w.pws_mib,
            w.idle_cpu_pct,
            w.idle_disk_write_ops,
            w.draw_ok
        );
    }
}

fn print_idle_summary(idle: &crate::perf_report::Idle3BoxReport) {
    println!(
        "idle_3box ({}s): anim_mean={:.3} ms anim_p95={:.3} ms (<= 2.0) anim_max={:.3} ms draw_ok={}",
        idle.idle_secs,
        idle.anim_frame_mean_ms,
        idle.anim_frame_p95_ms,
        idle.anim_frame_max_ms,
        idle.draw_ok
    );
    println!(
        "idle_3box_mem_io: pws={} B ({:.3} MB / {:.3} MiB <= 30.0) ws={:.3} MiB commit={:.3} MiB idle_cpu={:.4}% loop_wakeups={}/{} ({:.3}/s) pdh_mean={:.3}/s pdh_steady={:.3}/s gpu={:.4}% pdh_ok={} disk_write_ops={}",
        idle.pws_bytes,
        idle.pws_mb,
        idle.pws_mib,
        idle.ws_mib,
        idle.commit_mib,
        idle.idle_cpu_pct,
        idle.idle_loop_wakeups,
        idle.idle_secs,
        idle.idle_loop_wakeups_per_sec,
        idle.pdh_wakeups_mean_per_sec,
        idle.pdh_wakeups_steady_per_sec,
        idle.gpu_util_pct,
        idle.pdh_ok,
        idle.idle_disk_write_ops
    );
}
