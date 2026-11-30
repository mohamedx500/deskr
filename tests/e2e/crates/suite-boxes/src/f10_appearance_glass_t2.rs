//! F10: Box Appearance & Frosted Glass (Tier 2 boundary and fallback tests).

use std::time::Instant;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::json;

use crate::box_ipc_helpers::create_box_ids;
use crate::helpers::{CLI_TIMEOUT, default_valid_config_toml, sandbox_temp_env};
use crate::ipc_types::default_placement;

/// Registers all `F10` Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F10-T2-01",
        title: "Out-of-range alpha or out-of-range RGB color rejected safely",
        feature: FeatureId::F10,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/appearance_invalid.toml"],
        run: f10_t2_01_invalid_alpha_color_rejected,
    },
    TestCase {
        id: "F10-T2-02",
        title: "Unknown title_visibility enum rejected cleanly without crashing host",
        feature: FeatureId::F10,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/appearance_invalid.toml"],
        run: f10_t2_02_invalid_title_visibility_rejected,
    },
    TestCase {
        id: "F10-T2-03",
        title: "Uninstalled or missing title font accepted safely with system font fallback",
        feature: FeatureId::F10,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/appearance_missing_assets.toml"],
        run: f10_t2_03_missing_font_fallback,
    },
    TestCase {
        id: "F10-T2-04",
        title: "Missing source wallpaper in --worker preblur fails cleanly without corrupt PNG",
        feature: FeatureId::F10,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ArtifactCheck],
        fixture_deps: &["m2/appearance_missing_assets.toml"],
        run: f10_t2_04_missing_wallpaper_fallback,
    },
    TestCase {
        id: "F10-T2-05",
        title: "Zero away_opacity rejected (<0.05 floor) and SetBoxesVisible recovers boxes",
        feature: FeatureId::F10,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/appearance_valid.toml"],
        run: f10_t2_05_zero_away_alpha_recoverable,
    },
    TestCase {
        id: "F10-T2-06",
        title: "Rapid box resize/move with frosted glass stays fast and responsive",
        feature: FeatureId::F10,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m2/appearance_valid.toml"],
        run: f10_t2_06_frosted_resize_frame_budget,
    },
];

fn f10_t2_01_invalid_alpha_color_rejected(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase2, "Phase 2") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/appearance_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "AlphaGuard", 40.0, 40.0, false)?;
    let bad_alpha = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "AlphaGuard",
            "frozen": false,
            "title_visibility": "Always",
            "opacity": 1.8,
            "away_opacity": 0.45
        }
    }))?;
    let bad_rgb = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "AlphaGuard",
            "frozen": false,
            "title_visibility": "Always",
            "opacity": 0.85,
            "away_opacity": 0.45,
            "color_rgb": 0x01FF_FFFFu32
        }
    }))?;
    let exit = session.shutdown()?;
    if bad_alpha.pointer("/Error/code") != Some(&json!("Validation"))
        || bad_rgb.pointer("/Error/code") != Some(&json!("Validation"))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Validation errors: alpha={bad_alpha} rgb={bad_rgb}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "opacity=1.8 and color_rgb>0xFFFFFF rejected with Validation".to_owned(),
    })
}

fn f10_t2_02_invalid_title_visibility_rejected(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase2, "Phase 2") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/appearance_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let bad = b"schema_version = 1\n[appearance]\ntitle_visibility = \"diagonal_blink\"\n";
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), bad)?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let diag = session.pipe.request_json(json!("GetDiagnostics"))?;
    let has_err = diag
        .pointer("/Diagnostics/last_config_error")
        .is_some_and(|v| !v.is_null());
    let exit = session.shutdown()?;
    if !has_err || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("invalid title_visibility did not record error: {diag}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "unknown title_visibility rejected cleanly with last_config_error".to_owned(),
    })
}

fn f10_t2_03_missing_font_fallback(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase2, "Phase 2") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(
        &ctx.fixtures
            .read_text("m2/appearance_missing_assets.toml")?,
    )?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "FallbackFont", 40.0, 40.0, false)?;
    let resp = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "FallbackFont",
            "frozen": false,
            "title_visibility": "Always",
            "opacity": 0.85,
            "away_opacity": 0.45,
            "title_font_family": "NonExistentDeskrFont_XYZ",
            "title_font_size_dip": 13.0
        }
    }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if resp != json!("Ack") || pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("missing font caused failure: resp={resp} pong={pong}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "uninstalled title font stored safely with DWrite system fallback".to_owned(),
    })
}

fn f10_t2_04_missing_wallpaper_fallback(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase2, "Phase 2") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(
        &ctx.fixtures
            .read_text("m2/appearance_missing_assets.toml")?,
    )?;
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    let out_png = ctx.sandbox.root().join("should_not_exist.png");
    let manifest = ctx.sandbox.root().join("missing_preblur.json");
    let spec = json!({
        "wallpaper_path": ctx.sandbox.root().join("missing_bg.png"),
        "out_png_path": out_png,
        "monitor_bounds_px": { "x": 0, "y": 0, "width": 800, "height": 600 },
        "target_rect_px": { "x": 0, "y": 0, "width": 320, "height": 240 },
        "dpi": 96,
        "blur_radius_px": 12,
        "position": "fill",
        "bg_rgb": 0,
        "max_edge_px": 480
    });
    ProbeRunner::write_bytes_atomic(&manifest, &serde_json::to_vec(&spec).unwrap_or_default())?;
    let job_arg = format!("preblur:{}", manifest.display());
    let env = sandbox_temp_env(ctx, None);
    let out = ProbeRunner::run_cli(
        &staged_exe,
        &["--worker", "--job", &job_arg],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if out.is_success() || out_png.exists() {
        return Ok(TestOutcome::Failed {
            reason: "missing wallpaper preblur unexpectedly exited 0 or wrote output".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "missing wallpaper preblur failed cleanly without corrupt PNG output".to_owned(),
    })
}

fn f10_t2_05_zero_away_alpha_recoverable(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase2, "Phase 2") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/appearance_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "RecoverBox", 40.0, 40.0, false)?;
    let zero_away = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "RecoverBox",
            "frozen": false,
            "title_visibility": "Always",
            "opacity": 0.85,
            "away_opacity": 0.0
        }
    }))?;
    let show = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": true } }))?;
    let exit = session.shutdown()?;
    if zero_away.pointer("/Error/code") != Some(&json!("Validation"))
        || show != json!("Ack")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Validation on away_opacity=0.0: {zero_away}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "away_opacity=0.0 rejected by 0.05 floor and SetBoxesVisible succeeded".to_owned(),
    })
}

fn f10_t2_06_frosted_resize_frame_budget(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase2, "Phase 2") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/appearance_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, _) = create_box_ids(&mut session, "ResizeGlass", 40.0, 40.0, false)?;
    let start = Instant::now();
    for step in 0..15u32 {
        let resp = session.pipe.request_json(json!({
            "UpdateBoxLayout": {
                "box_id": box_id,
                "placement": default_placement(40.0 + (step as f32) * 8.0, 40.0, false)
            }
        }))?;
        if resp != json!("Ack") {
            return Ok(TestOutcome::Failed {
                reason: format!("resize step {step} failed: {resp}"),
            });
        }
    }
    let elapsed_ms = start.elapsed().as_millis();
    let exit = session.shutdown()?;
    if elapsed_ms > 1500 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("15 frosted layout updates took {elapsed_ms}ms"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("15 frosted-glass layout updates completed in {elapsed_ms} ms"),
    })
}
