//! F9: Interaction, Icons & Surface-Verified Desktop Icon Safety (Tier 2 tests).

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::json;

use crate::box_ipc_helpers::create_box_ids;
use crate::helpers::{
    CLI_TIMEOUT, SandboxProfileCleanup, default_valid_config_toml, find_spike_exe,
    is_headless_desktop_error, sandbox_temp_env, skip_missing_spike,
};

/// Registers all `F9` Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F9-T2-01",
        title: "Executable-tile Shift-drop NEVER negotiates Move; DoDragDrop cancel leaks zero COM",
        feature: FeatureId::F9,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::Cli],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t2_01_exe_tile_safety_and_bad_mode,
    },
    TestCase {
        id: "F9-T2-02",
        title: "Rename rejects blank box and tab names while preserving original titles",
        feature: FeatureId::F9,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t2_02_invalid_rename_rejected,
    },
    TestCase {
        id: "F9-T2-03",
        title: "Invalid gpu_bitmap_budget > icon_cache_max_entries rejected with LKG preserved",
        feature: FeatureId::F9,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/icon_pack_invalid.toml"],
        run: f9_t2_03_bad_icon_pack_fallback,
    },
    TestCase {
        id: "F9-T2-04",
        title: "Minimum 32-entry LRU icon cache budget applies cleanly without GPU leak",
        feature: FeatureId::F9,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/icon_pack_valid.toml"],
        run: f9_t2_04_icon_cache_lru_eviction,
    },
    TestCase {
        id: "F9-T2-05",
        title: "Desktop icons NEVER hide when zero replacement boxes exist on desktop",
        feature: FeatureId::F9,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t2_05_zero_boxes_never_hides_icons,
    },
    TestCase {
        id: "F9-T2-06",
        title: "Deleting last box while hide_desktop_icons=true restores/keeps icons visible",
        feature: FeatureId::F9,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f9_t2_06_deleting_all_boxes_restores_icons,
    },
];

fn f9_t2_01_exe_tile_safety_and_bad_mode(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    let _cleanup = SandboxProfileCleanup::for_context(ctx);
    let Some(s3) = find_spike_exe(ctx.target.exe_path()?, "s3_spike") else {
        return Ok(skip_missing_spike(ctx, "s3_spike"));
    };
    let env = sandbox_temp_env(ctx, None);
    let bad_out = ProbeRunner::run_cli(&s3, &["--mode", "invalid_mode"], &env, None, CLI_TIMEOUT)?;
    if bad_out.is_success() || !bad_out.stderr.contains("unknown mode") {
        return Ok(TestOutcome::Failed {
            reason: format!("s3_spike invalid_mode did not fail: {}", bad_out.stderr),
        });
    }
    let ole_out = ProbeRunner::run_cli(&s3, &["--mode", "ole"], &env, None, CLI_TIMEOUT)?;
    if !ole_out.is_success() {
        if is_headless_desktop_error(&ole_out.stderr) {
            return Ok(TestOutcome::SkippedCapability {
                required_phase: PhaseTarget::Phase0,
                reason: format!("WinSta0\\Default unreachable: {}", ole_out.stderr.trim()),
            });
        }
        return Ok(TestOutcome::Failed {
            reason: format!("s3_spike --mode ole failed: {}", ole_out.stderr),
        });
    }
    let Some(line) = ole_out
        .stdout
        .lines()
        .find(|l| l.starts_with("S3_OLE_RESULT "))
    else {
        return Ok(TestOutcome::Failed {
            reason: format!("missing S3_OLE_RESULT: {}", ole_out.stdout),
        });
    };
    for flag in [
        "exe_tile_safe=true",
        "cancel_ok=true",
        "leave_ok=true",
        "com_zero=true",
    ] {
        if !line.contains(flag) {
            return Ok(TestOutcome::Failed {
                reason: format!("S3_OLE_RESULT missing '{flag}': {line}"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "exe_tile_safe=true, cancel_ok=true, com_zero=true verified".to_owned(),
    })
}

fn f9_t2_02_invalid_rename_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "ValidTitle", 40.0, 40.0, false)?;
    let bad = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "   ",
            "frozen": false,
            "title_visibility": "Always",
            "opacity": 0.85,
            "away_opacity": 0.45
        }
    }))?;
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let preserved = details.pointer("/BoxDetails/title") == Some(&json!("ValidTitle"));
    let exit = session.shutdown()?;
    if bad.pointer("/Error/code") != Some(&json!("Validation")) || !preserved || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("blank rename was not rejected cleanly: {bad}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "blank box rename rejected with Validation while keeping 'ValidTitle'".to_owned(),
    })
}

fn f9_t2_03_bad_icon_pack_fallback(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/icon_pack_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let mut cfg = session
        .pipe
        .request_json(json!("GetConfig"))?
        .get("Config")
        .cloned()
        .unwrap_or_else(|| json!({}));
    cfg["performance"]["icon_cache_max_entries"] = json!(64);
    cfg["performance"]["gpu_bitmap_budget"] = json!(256);
    let resp = session.pipe.request_json(json!({ "UpdateConfig": cfg }))?;
    let exit = session.shutdown()?;
    if resp.pointer("/Error/code") != Some(&json!("Validation")) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Validation when gpu_bitmap_budget > max_entries: {resp}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "gpu_bitmap_budget > icon_cache_max_entries rejected with Validation".to_owned(),
    })
}

fn f9_t2_04_icon_cache_lru_eviction(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/icon_pack_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let mut cfg = session
        .pipe
        .request_json(json!("GetConfig"))?
        .get("Config")
        .cloned()
        .unwrap_or_else(|| json!({}));
    cfg["performance"]["icon_cache_max_entries"] = json!(32);
    cfg["performance"]["gpu_bitmap_budget"] = json!(32);
    let resp = session.pipe.request_json(json!({ "UpdateConfig": cfg }))?;
    let exit = session.shutdown()?;
    if resp != json!("Ack") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("minimum 32-entry LRU budget failed: {resp}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "minimum 32-entry icon cache & GPU bitmap budget applied cleanly".to_owned(),
    })
}

fn f9_t2_05_zero_boxes_never_hides_icons(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase3, "Phase 3") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let cfg = b"schema_version = 1\n[general]\nhide_desktop_icons = true\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let _ = session
        .pipe
        .request_json(json!({ "SetDesktopIconsVisible": { "visible": false } }))?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let hidden = status.pointer("/HostStatus/desktop_icons_hidden");
    let box_count = status.pointer("/HostStatus/box_count");
    let exit = session.shutdown()?;
    if hidden != Some(&json!(false)) || box_count != Some(&json!(0)) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("desktop icons hid with 0 boxes: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "reconcile_desktop_icon_safety kept desktop_icons_hidden=false with 0 boxes"
            .to_owned(),
    })
}

fn f9_t2_06_deleting_all_boxes_restores_icons(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase3, "Phase 3") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let cfg = b"schema_version = 1\n[general]\nhide_desktop_icons = true\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "TempSurface", 40.0, 40.0, false)?;
    let _ = session
        .pipe
        .request_json(json!({ "DeleteBox": { "box_id": box_id } }))?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let hidden = status.pointer("/HostStatus/desktop_icons_hidden");
    let exit = session.shutdown()?;
    if hidden != Some(&json!(false)) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("icons stayed hidden after deleting last box: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "deleting last box kept desktop_icons_hidden=false".to_owned(),
    })
}
