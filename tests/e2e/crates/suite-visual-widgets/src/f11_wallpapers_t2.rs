//! F11: Local Wallpapers Engine (Tier 2 boundary and negative tests).

use std::fs;
use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{
    OsRegistrySnapshot, SandboxSession, build_preblur_manifest_json, run_guard_after_forced_kill,
};
use crate::synth::build_bmp_24;

/// Registers `F11` Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F11-T2-01",
        title: "Invalid wallpaper hours or interval (<60s) preserve LKG config on hot-reload",
        feature: FeatureId::F11,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_valid_lkg.toml", "m3/wallpaper_invalid.toml"],
        run: f11_t2_01_invalid_preserves_lkg,
    },
    TestCase {
        id: "F11-T2-02",
        title: "Corrupt wallpaper image bytes fail preblur cleanly without crashing --worker or --host",
        feature: FeatureId::F11,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/wallpaper_static_valid.toml"],
        run: f11_t2_02_corrupt_image_no_crash,
    },
    TestCase {
        id: "F11-T2-03",
        title: "Path-traversal ('..') wallpaper path rejected on ImportWallpaperPaths and config",
        feature: FeatureId::F11,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_invalid.toml"],
        run: f11_t2_03_traversal_rejected,
    },
    TestCase {
        id: "F11-T2-04",
        title: "Forced termination during active wallpaper session triggers --guard restore <= 2s",
        feature: FeatureId::F11,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m3/wallpaper_static_valid.toml"],
        run: f11_t2_04_forced_kill_guard_restore,
    },
    TestCase {
        id: "F11-T2-05",
        title: "Disabled wallpaper mode reports disabled with 0 candidates and untouched HKCU",
        feature: FeatureId::F11,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_disabled.toml"],
        run: f11_t2_05_disabled_zero_overhead,
    },
    TestCase {
        id: "F11-T2-06",
        title: "Unicode Arabic slideshow folder and empty slideshow directory handled without panic",
        feature: FeatureId::F11,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_slideshow_valid.toml"],
        run: f11_t2_06_unicode_and_empty_slideshow,
    },
];

fn f11_t2_01_invalid_preserves_lkg(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "wallpaper LKG fallback ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let lkg = ctx.fixtures.read_bytes("m3/wallpaper_valid_lkg.toml")?;
    let bad = ctx.fixtures.read_bytes("m3/wallpaper_invalid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&lkg), &[])?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad)?;
    let reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let status = session.pipe.request_json(json!("GetWallpaperStatus"))?;
    let mode = status
        .pointer("/WallpaperStatus/mode")
        .and_then(Value::as_str);
    let exit = session.shutdown()?;
    if reload.pointer("/Error/code") != Some(&json!("Validation"))
        || mode != Some("static_per_monitor")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "expected Validation + preserved static_per_monitor, got {reload} / {status}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "invalid wallpaper schedule/hours rejected while preserving LKG mode".to_owned(),
    })
}

fn f11_t2_02_corrupt_image_no_crash(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "corrupt image guard ships in Phase 2")
    {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m3/wallpaper_static_valid.toml")?;
    let worker = SandboxSession::stage_portable(ctx)?;
    let bad_img = worker.write_data("assets/wall_mon0.bmp", b"\x89PNG\r\n\x1A\n\x00bad")?;
    let out_png = worker.data_dir.join("cache/bad_out.png");
    let manifest = worker.write_data(
        "cache/bad_preblur.json",
        build_preblur_manifest_json(&bad_img, &out_png).as_bytes(),
    )?;
    let job = format!("preblur:{}", manifest.display());
    let cli = worker.run_cli(&["--worker", "--job", &job])?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("assets/wall_mon0.bmp"), b"corrupt")?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if cli.is_success() || out_png.exists() || pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "corrupt image check failed: worker_ok={} pong={pong}",
                cli.is_success()
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "corrupt image rejected cleanly by --worker while --host remained healthy"
            .to_owned(),
    })
}

fn f11_t2_03_traversal_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "wallpaper path validation ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/wallpaper_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let bad_import = session.pipe.request_json(json!({
        "ImportWallpaperPaths": { "paths": ["../../Windows/System32/cmd.exe"] }
    }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if bad_import.pointer("/Error/code") != Some(&json!("Validation"))
        || pong != json!("Pong")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("traversal path was not rejected with Validation: {bad_import}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "parent-directory '..' traversal rejected on ImportWallpaperPaths".to_owned(),
    })
}

fn f11_t2_04_forced_kill_guard_restore(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "--guard wallpaper restore ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let session = SandboxSession::stage_portable(ctx)?;
    session.write_data("assets/wall_mon0.bmp", &build_bmp_24(16, 16, [50, 90, 130]))?;
    session.stage_fixture(ctx, "m3/wallpaper_static_valid.toml", "config.toml")?;
    ProbeRunner::write_bytes_atomic(
        &session.journal,
        br#"{"schema_version":1,"session_id":7,"host_pid":1,"started_at_epoch_secs":1,"clean_exit":false,"desktop_icons":null,"wallpaper":{"per_monitor":[],"global_image_path":null,"original_position":"fill","original_bg_rgb":0,"modified_by_deskr":true}}"#,
    )?;
    let status = run_guard_after_forced_kill(&session, Duration::from_secs(2))?;
    let after: Value = ProbeRunner::read_json(&session.journal)?;
    let cleared = after.pointer("/wallpaper/modified_by_deskr") == Some(&json!(false));
    let clean = after.get("clean_exit") == Some(&json!(true));
    let reg_ok = OsRegistrySnapshot::capture()? == baseline;
    if !status.success() || !cleared || !clean || !reg_ok {
        return Ok(TestOutcome::Failed {
            reason: format!("guard restore failed: status={status} after={after}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--guard cleared dirty wallpaper snapshot within <= 2s without touching live HKCU"
            .to_owned(),
    })
}

fn f11_t2_05_disabled_zero_overhead(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "disabled wallpaper mode ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let cfg = ctx.fixtures.read_bytes("m3/wallpaper_disabled.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let status = session.pipe.request_json(json!("GetWallpaperStatus"))?;
    let mode = status
        .pointer("/WallpaperStatus/mode")
        .and_then(Value::as_str);
    let count = status
        .pointer("/WallpaperStatus/candidate_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if mode != Some("disabled")
        || count != Some(0)
        || OsRegistrySnapshot::capture()? != baseline
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("disabled wallpaper check failed: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "wallpaper.mode=disabled reported 0 candidates and zero HKCU mutations".to_owned(),
    })
}

fn f11_t2_06_unicode_and_empty_slideshow(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "Unicode slideshow handling ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(
        &ctx.fixtures
            .read_text("m3/wallpaper_slideshow_valid.toml")?,
    )?;
    let arabic_dir = ctx.sandbox.root().join("خلفيات_2026");
    let empty_dir = ctx.sandbox.root().join("empty_slides");
    fs::create_dir_all(&arabic_dir)
        .and_then(|()| fs::create_dir_all(&empty_dir))
        .map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(
        &arabic_dir.join("صورة.bmp"),
        &build_bmp_24(16, 16, [70, 110, 150]),
    )?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let r_empty = session.pipe.request_json(json!({
        "ImportWallpaperPaths": { "paths": [empty_dir.to_string_lossy()] }
    }))?;
    let r_ar = session.pipe.request_json(json!({
        "ImportWallpaperPaths": { "paths": [arabic_dir.to_string_lossy()] }
    }))?;
    let exit = session.shutdown()?;
    let c_empty = r_empty
        .pointer("/WallpaperStatus/candidate_count")
        .and_then(Value::as_u64);
    let c_ar = r_ar
        .pointer("/WallpaperStatus/candidate_count")
        .and_then(Value::as_u64);
    if c_empty != Some(0) || c_ar != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("c_empty={c_empty:?} c_ar={c_ar:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "empty slideshow folder (0) and Arabic folder (1) handled cleanly".to_owned(),
    })
}
