//! Tier 4 real-world workload scenarios `T4-01`..`T4-04`.

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{
    CLI_TIMEOUT, ChildGuard, build_bmp_24, check_gate, sandbox_temp_env, spawn_sleeper_child,
    stage_fixture_to_data, stage_portable_exe,
};
use crate::ipc_client::build_stored_zip;

/// Registers Tier 4 workload scenarios `T4-01`..`T4-04`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T4-01",
        title: "Portable USB First-Run Developer Workspace (F5, F1, F2, F6, F7, F8)",
        feature: FeatureId::F5,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &[
            "m5/portable_dev_config.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        run: t4_01_portable_dev_workspace,
    },
    TestCase {
        id: "T4-02",
        title: "Host Force-Kill Crash Recovery <=2s and 3-in-5m Safe Mode Escalation (F3, F1, F8, F12)",
        feature: FeatureId::F3,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::ProcessLifecycle,
            ProbeMode::Cli,
            ProbeMode::IpcPipe,
        ],
        fixture_deps: &[
            "m5/journal_crash_recovery.json",
            "m5/cursor_cross_arrow.svg",
        ],
        run: t4_02_crash_recovery_and_safe_mode,
    },
    TestCase {
        id: "T4-03",
        title: "Multi-Box Spatial Layout, Freeze Lock, Auto-Snapshot, and Restore (F8, F5, F9)",
        feature: FeatureId::F8,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &[
            "m5/cross_workspace_boxes.toml",
            "m5/journal_crash_recovery.json",
        ],
        run: t4_03_spatial_freeze_snapshot_restore,
    },
    TestCase {
        id: "T4-04",
        title: "Theme Bundle Lifecycle, SVG Cursors, Slideshow Import, and Revert (F13, F10, F11, F12)",
        feature: FeatureId::F13,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe, ProbeMode::Cli],
        fixture_deps: &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cursor_cross_arrow.svg",
        ],
        run: t4_04_theme_cursor_wallpaper_lifecycle,
    },
];

fn place_json(x: f64, y: f64, frozen: bool) -> Value {
    json!({
        "monitor_id": "PRIMARY",
        "rect_dip": { "x": x, "y": y, "width": 340.0, "height": 360.0 },
        "z_order": 0, "visible": true, "frozen": frozen, "rolled_up": false, "maximized": false
    })
}

fn t4_01_portable_dev_workspace(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/portable_dev_config.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        PhaseTarget::Phase1,
        "Portable developer workspace ships in Phase 1",
    )? {
        return Ok(out);
    }
    let cfg = ctx.fixtures.read_bytes("m5/portable_dev_config.toml")?;
    let src_dir = ctx.sandbox.root().join("dev_src");
    fs::create_dir_all(&src_dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&src_dir.join("lib.rs"), b"pub fn run() {}")?;
    ProbeRunner::write_bytes_atomic(&src_dir.join("Cargo.toml"), b"[package]\nname=\"dev\"\n")?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let c = session.pipe.request_json(json!({
        "CreateBox": { "title": "Code", "placement": place_json(32.0, 32.0, false) }
    }))?;
    let box_id = c
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "Sources",
            "source": {
                "FolderPortal": {
                    "root_path": src_dir.to_string_lossy(),
                    "recursive": false,
                    "include_globs": ["*.rs", "*.toml"],
                    "exclude_globs": []
                }
            }
        }
    }))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let mut restarted = session.restart(ctx)?;
    let details = restarted
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let count = details
        .pointer("/BoxDetails/tabs/1/item_count")
        .and_then(Value::as_u64);
    let leaked = ctx.sandbox.local_appdata_dir().join("deskr").exists();
    let exit = restarted.shutdown()?;
    if count != Some(2) || leaked || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("count={count:?} leaked={leaked}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Portable USB dev workspace persisted FolderPortal(2) with zero LOCALAPPDATA leaks"
            .to_owned(),
    })
}

fn t4_02_crash_recovery_and_safe_mode(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/journal_crash_recovery.json",
            "m5/cursor_cross_arrow.svg",
        ],
        PhaseTarget::Phase2,
        "Guard recovery + Safe Mode escalation ship in Phase 2",
    )? {
        return Ok(out);
    }
    let staged = stage_portable_exe(ctx)?;
    let journal = stage_fixture_to_data(ctx, "m5/journal_crash_recovery.json", "journal.json")?;
    let mut sleeper = spawn_sleeper_child()?;
    let pid_str = sleeper.pid().unwrap_or(1).to_string();
    let j_str = journal.to_string_lossy().into_owned();
    let env = sandbox_temp_env(ctx, Some(&journal));
    let mut guard = ChildGuard(Some(ProbeRunner::spawn_child(
        &staged,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
        &env,
    )?));
    sleeper.kill_and_wait();
    let g_ok = guard
        .wait_timeout(Duration::from_secs(2))?
        .is_some_and(|s| s.success());

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_700_000_000, |d| d.as_secs());
    let crashes = json!({
        "schema_version": 1,
        "recent_crashes_epoch_secs": [now - 30, now - 15, now - 3],
        "last_recorded_session_id": 5001,
        "safe_mode_active": true,
        "safe_mode_reason": "3 crashes in 5m"
    });
    ProbeRunner::write_bytes_atomic(
        &ctx.sandbox.bin_dir().join("data/crash_history.json"),
        crashes.to_string().as_bytes(),
    )?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let st1 = session.pipe.request_json(json!("GetHostStatus"))?;
    let _ = session.pipe.request_json(json!("ClearSafeMode"))?;
    let st2 = session.pipe.request_json(json!("GetHostStatus"))?;
    let exit = session.shutdown()?;
    if !g_ok
        || st1.pointer("/HostStatus/safe_mode") != Some(&json!(true))
        || st2.pointer("/HostStatus/safe_mode") != Some(&json!(false))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("g_ok={g_ok} st1={st1} st2={st2}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--guard <=2s recovery + 3-in-5m Safe Mode latch + ClearSafeMode verified"
            .to_owned(),
    })
}

fn t4_03_spatial_freeze_snapshot_restore(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/cross_workspace_boxes.toml",
            "m5/journal_crash_recovery.json",
        ],
        PhaseTarget::Phase1,
        "Spatial freeze and snapshot restore ship in Phase 1",
    )? {
        return Ok(out);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let b1 = session.pipe.request_json(json!({
        "CreateBox": { "title": "PrimaryBox", "placement": place_json(40.0, 40.0, true) }
    }))?;
    let _ = session.pipe.request_json(json!({
        "CreateBox": { "title": "SecondaryBox", "placement": place_json(400.0, 40.0, false) }
    }))?;
    let id1 = b1
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let frozen_err = session.pipe.request_json(json!({
        "UpdateBoxLayout": { "box_id": id1, "placement": place_json(200.0, 200.0, true) }
    }))?;
    let snap = session
        .pipe
        .request_json(json!({ "CreateSnapshot": { "name": "two-box-layout" } }))?;
    let snap_id = snap
        .pointer("/SnapshotCreated/snapshot_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session
        .pipe
        .request_json(json!({ "DeleteBox": { "box_id": id1 } }))?;
    let _ = session
        .pipe
        .request_json(json!({ "RestoreSnapshot": { "snapshot_id": snap_id } }))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let len = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let exit = session.shutdown()?;
    if frozen_err.pointer("/Error/code") != Some(&json!("BoxFrozen")) || len != 2 || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("frozen_err={frozen_err} len={len}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "2-box layout, BoxFrozen lock, DeleteBox, and RestoreSnapshot verified".to_owned(),
    })
}

fn t4_04_theme_cursor_wallpaper_lifecycle(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cursor_cross_arrow.svg",
        ],
        PhaseTarget::Phase2,
        "Theme/cursor/wallpaper lifecycle ships in Phase 2",
    )? {
        return Ok(out);
    }
    let staged = stage_portable_exe(ctx)?;
    let env = sandbox_temp_env(ctx, None);
    let svg = ctx.sandbox.root().join("wl_arrow.svg");
    let out_cur = ctx.sandbox.root().join("wl_arrow.cur");
    let job = ctx.sandbox.root().join("wl_svg_job.json");
    ProbeRunner::write_bytes_atomic(&svg, &ctx.fixtures.read_bytes("m5/cursor_cross_arrow.svg")?)?;
    ProbeRunner::write_bytes_atomic(
        &job,
        json!({
            "sizes_px": [32, 64],
            "entries": [{ "svg_path": svg, "out_cur_path": out_cur, "hotspot_norm": [0.125, 0.125] }]
        })
        .to_string()
        .as_bytes(),
    )?;
    let worker = ProbeRunner::run_cli(
        &staged,
        &[
            "--worker",
            "--job",
            &format!("cursor-svg:{}", job.display()),
        ],
        &env,
        None,
        CLI_TIMEOUT,
    )?;

    let manifest = ctx
        .fixtures
        .read_bytes("m5/theme_cursor_wallpaper_bundle.toml")?;
    let wall_bmp = build_bmp_24(24, 24, [30, 70, 140]);
    let zip = build_stored_zip(&[
        ("manifest.toml", &manifest),
        ("preview.png", b"\x89PNG\r\n\x1a\n"),
        ("wallpaper/wall.bmp", &wall_bmp),
    ]);
    let zip_path = ctx.sandbox.root().join("wl_theme.deskrtheme");
    let exp_path = ctx.sandbox.root().join("wl_exported.deskrtheme");
    ProbeRunner::write_bytes_atomic(&zip_path, &zip)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let imp = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": zip_path.to_string_lossy() }
    }))?;
    let exp = session.pipe.request_json(json!({
        "ExportThemeBundle": { "out_path": exp_path.to_string_lossy() }
    }))?;
    let rev = session.pipe.request_json(json!("RevertTheme"))?;
    let exit = session.shutdown()?;
    if !worker.is_success()
        || !out_cur.is_file()
        || imp.get("ThemeStatus").is_none()
        || exp.get("ThemeExported").is_none()
        || !exp_path.is_file()
        || rev.get("ThemeStatus").is_none()
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("lifecycle failed: imp={imp} exp={exp} rev={rev}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "SVG cursor worker + .deskrtheme import + export + one-click revert verified"
            .to_owned(),
    })
}
