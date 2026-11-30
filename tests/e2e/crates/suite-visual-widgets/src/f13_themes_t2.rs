//! F13: Themes & Personalization (Tier 2 boundary and security tests).

use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{OsRegistrySnapshot, SandboxSession, run_guard_after_forced_kill};
use crate::synth::{build_rgba_png, build_stored_zip, build_zip_bomb_header, contrast_ratio_hex};

/// Registers `F13` Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F13-T2-01",
        title: ".deskrtheme zip-slip traversal ('../') rejected before disk extraction",
        feature: FeatureId::F13,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/theme_manifest_valid.toml"],
        run: f13_t2_01_zip_slip_rejected,
    },
    TestCase {
        id: "F13-T2-02",
        title: "Corrupt .deskrtheme archive and oversized zip-bomb entry rejected safely",
        feature: FeatureId::F13,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/theme_manifest_invalid.toml"],
        run: f13_t2_02_corrupt_zip_bomb_rejected,
    },
    TestCase {
        id: "F13-T2-03",
        title: "Theme bundle with missing referenced wallpaper asset aborts atomically",
        feature: FeatureId::F13,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m3/theme_missing_asset_invalid.toml"],
        run: f13_t2_03_missing_asset_atomic_rollback,
    },
    TestCase {
        id: "F13-T2-04",
        title: "Invalid theme id traversal and out-of-range icon spacing rejected on reload",
        feature: FeatureId::F13,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/theme_forbidden_mod_invalid.toml"],
        run: f13_t2_04_forbidden_system_mod_rejected,
    },
    TestCase {
        id: "F13-T2-05",
        title: "Unsupported theme schema_version=99 and low-contrast palette rejected",
        feature: FeatureId::F13,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/theme_low_contrast_invalid.toml"],
        run: f13_t2_05_low_contrast_schema_rejected,
    },
    TestCase {
        id: "F13-T2-06",
        title: "Force-kill --host after personalization triggers --guard rollback <= 2s",
        feature: FeatureId::F13,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m3/theme_manifest_valid.toml"],
        run: f13_t2_06_forced_kill_guard_theme_rollback,
    },
];

fn f13_t2_01_zip_slip_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "zip-slip protection ships in Phase 2")
    {
        return Ok(skip);
    }
    let manifest = ctx.fixtures.read_bytes("m3/theme_manifest_valid.toml")?;
    let evil_zip = build_stored_zip(&[
        ("../../escaped_payload.txt", b"escape-attempt"),
        ("manifest.toml", &manifest),
    ]);
    let zip_path = ctx.sandbox.root().join("evil_slip.deskrtheme");
    ProbeRunner::write_bytes_atomic(&zip_path, &evil_zip)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": zip_path.to_string_lossy() }
    }))?;
    let escaped = ctx.sandbox.root().join("escaped_payload.txt").exists()
        || session.data_dir.join("escaped_payload.txt").exists();
    let exit = session.shutdown()?;
    if reply.pointer("/Error/code") != Some(&json!("Validation")) || escaped || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("zip-slip check failed: reply={reply} escaped={escaped}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "zip-slip '../' archive rejected before writing any file to disk".to_owned(),
    })
}

fn f13_t2_02_corrupt_zip_bomb_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "bounded zip parser ships in Phase 2")
    {
        return Ok(skip);
    }
    let _ = ctx.fixtures.read_bytes("m3/theme_manifest_invalid.toml")?;
    let corrupt = ctx.sandbox.root().join("corrupt.deskrtheme");
    let bomb = ctx.sandbox.root().join("bomb.deskrtheme");
    ProbeRunner::write_bytes_atomic(&corrupt, b"PK\x03\x04truncated")?;
    ProbeRunner::write_bytes_atomic(&bomb, &build_zip_bomb_header(u32::MAX))?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let r1 = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": corrupt.to_string_lossy() }
    }))?;
    let r2 = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": bomb.to_string_lossy() }
    }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if r1.pointer("/Error/code") != Some(&json!("Validation"))
        || r2.pointer("/Error/code") != Some(&json!("Validation"))
        || pong != json!("Pong")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("corrupt/bomb check failed: r1={r1} r2={r2}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "truncated PKZIP and u32::MAX zip-bomb header rejected safely".to_owned(),
    })
}

fn f13_t2_03_missing_asset_atomic_rollback(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "missing asset rollback ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let manifest = ctx
        .fixtures
        .read_bytes("m3/theme_missing_asset_invalid.toml")?;
    let preview = build_rgba_png(4, 4, false);
    let zip = build_stored_zip(&[("manifest.toml", &manifest), ("preview.png", &preview)]);
    let zip_path = ctx.sandbox.root().join("missing_wall.deskrtheme");
    ProbeRunner::write_bytes_atomic(&zip_path, &zip)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": zip_path.to_string_lossy() }
    }))?;
    let status = session.pipe.request_json(json!("GetThemeStatus"))?;
    let active = status.pointer("/ThemeStatus/active_theme_id");
    let exit = session.shutdown()?;
    if reply.pointer("/Error/code") != Some(&json!("Validation"))
        || active != Some(&Value::Null)
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("missing asset bundle not rolled back: {reply} / {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "missing declared wallpaper_entry aborted bundle import atomically".to_owned(),
    })
}

fn f13_t2_04_forbidden_system_mod_rejected(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "theme validation ships in Phase 2")
    {
        return Ok(skip);
    }
    let bad = ctx
        .fixtures
        .read_bytes("m3/theme_forbidden_mod_invalid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad)?;
    let reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let status = session.pipe.request_json(json!("GetThemeStatus"))?;
    let exit = session.shutdown()?;
    if reload.pointer("/Error/code") != Some(&json!("Validation"))
        || status.pointer("/ThemeStatus/active_theme_id") != Some(&Value::Null)
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("forbidden theme config not rejected: {reload} / {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "traversal active_theme_id and invalid icon bounds rejected with Validation"
            .to_owned(),
    })
}

fn f13_t2_05_low_contrast_schema_rejected(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "theme schema check ships in Phase 2")
    {
        return Ok(skip);
    }
    let ratio = contrast_ratio_hex("#777777", "#808080").unwrap_or(21.0);
    let raw = ctx
        .fixtures
        .read_bytes("m3/theme_low_contrast_invalid.toml")?;
    let preview = build_rgba_png(4, 4, false);
    let zip = build_stored_zip(&[("manifest.toml", &raw), ("preview.png", &preview)]);
    let zip_path = ctx.sandbox.root().join("schema99.deskrtheme");
    ProbeRunner::write_bytes_atomic(&zip_path, &zip)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": zip_path.to_string_lossy() }
    }))?;
    let exit = session.shutdown()?;
    if ratio >= 4.5 || reply.pointer("/Error/code") != Some(&json!("Validation")) || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("ratio={ratio:.2} reply={reply}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("schema_version=99 and {ratio:.2}:1 contrast rejected cleanly"),
    })
}

fn f13_t2_06_forced_kill_guard_theme_rollback(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "--guard personalization rollback ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/theme_manifest_valid.toml")?)?;
    let baseline = OsRegistrySnapshot::capture()?;
    let session = SandboxSession::stage_portable(ctx)?;
    ProbeRunner::write_bytes_atomic(
        &session.journal,
        br#"{"schema_version":1,"session_id":11,"host_pid":1,"started_at_epoch_secs":1,"clean_exit":false,"desktop_icons":null,"personalization":{"original_taskbar_al":1,"original_auto_hide":null,"original_transparency":1,"original_icon_size":48,"modified_fields_tracked":true,"modified_taskbar_al":true,"modified_by_deskr":true}}"#,
    )?;
    let status = run_guard_after_forced_kill(&session, Duration::from_secs(2))?;
    let after: Value = ProbeRunner::read_json(&session.journal)?;
    let cleared = after.pointer("/personalization/modified_by_deskr") == Some(&json!(false));
    let clean = after.get("clean_exit") == Some(&json!(true));
    if !status.success() || !cleared || !clean || OsRegistrySnapshot::capture()? != baseline {
        return Ok(TestOutcome::Failed {
            reason: format!("--guard personalization rollback failed: {after}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--guard rolled back personalization snapshot within <= 2s".to_owned(),
    })
}
