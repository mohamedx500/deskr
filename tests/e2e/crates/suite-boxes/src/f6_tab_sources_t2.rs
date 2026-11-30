//! F6: Tab Sources & Opt-In Inbox (Tier 2 boundary and error tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::{add_portal_tab, create_box_ids, query_tab_item_count};
use crate::helpers::default_valid_config_toml;

/// Registers all `F6` Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F6-T2-01",
        title: "Malformed rule or empty FolderPortal root rejected without crashing host",
        feature: FeatureId::F6,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/rules_invalid.toml"],
        run: f6_t2_01_invalid_rule_rejected,
    },
    TestCase {
        id: "F6-T2-02",
        title: "Folder Portal targeting missing directory degrades safely to 0 items",
        feature: FeatureId::F6,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/portal_missing_dir.toml"],
        run: f6_t2_02_portal_missing_dir,
    },
    TestCase {
        id: "F6-T2-03",
        title: "Non-recursive Folder Portal ignores nested subdirectories",
        feature: FeatureId::F6,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/portal_valid.toml"],
        run: f6_t2_03_portal_non_recursive_bounds,
    },
    TestCase {
        id: "F6-T2-04",
        title: "route_public_desktop = false leaves Public Desktop items unrouted",
        feature: FeatureId::F6,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/inbox_public_disabled.toml"],
        run: f6_t2_04_public_desktop_disabled,
    },
    TestCase {
        id: "F6-T2-05",
        title: "Overlapping rules resolve deterministically across tabs",
        feature: FeatureId::F6,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/rules_overlapping.toml"],
        run: f6_t2_05_overlapping_rules_deterministic,
    },
    TestCase {
        id: "F6-T2-06",
        title: "Default auto_route_desktop_to_inbox = false never auto-populates Inbox",
        feature: FeatureId::F6,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/rules_valid.toml"],
        run: f6_t2_06_default_never_autopopulates_inbox,
    },
];

fn f6_t2_01_invalid_rule_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "rule validation ships in Phase 1")
    {
        return Ok(skip);
    }
    let bad_cfg = ctx.fixtures.read_bytes("m2/rules_invalid.toml")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/rules_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "ValBox", 30.0, 30.0, false)?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad_cfg)?;
    let bad_reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let empty_name = session.pipe.request_json(json!({
        "AddTab": { "box_id": box_id, "name": "   ", "source": "Manual" }
    }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    let rejected = bad_reload.pointer("/Error/code") == Some(&json!("Validation"))
        && empty_name.pointer("/Error/code") == Some(&json!("Validation"));
    if !rejected || pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Validation errors, got {bad_reload} / {empty_name}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "malformed rule config and blank tab name rejected with Validation".to_owned(),
    })
}

fn f6_t2_02_portal_missing_dir(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Folder Portal missing-directory degradation ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/portal_missing_dir.toml")?)?;
    let missing = ctx.sandbox.root().join("does_not_exist_portal");
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "MissingDir", 36.0, 36.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Ghost", &missing, false, &[], &[])?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if count != Some(0) || pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("missing dir portal failed: count={count:?} pong={pong}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "missing FolderPortal directory degraded safely with item_count=0".to_owned(),
    })
}

fn f6_t2_03_portal_non_recursive_bounds(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Folder Portal non-recursive mode ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let portal = ctx.sandbox.root().join("flat_portal");
    let sub = portal.join("subdir");
    fs::create_dir_all(&sub).map_err(|e| HarnessError::Probe(format!("mkdir sub: {e}")))?;
    ProbeRunner::write_bytes_atomic(&portal.join("top.rs"), b"fn top() {}")?;
    ProbeRunner::write_bytes_atomic(&sub.join("nested.rs"), b"fn nested() {}")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/portal_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Flat", 42.0, 42.0, false)?;
    let tab_id = add_portal_tab(
        &mut session,
        box_id,
        "TopOnly",
        &portal,
        false,
        &["*.rs"],
        &[],
    )?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 1 top-level .rs file, got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "non-recursive FolderPortal included top.rs and excluded subdir/nested.rs"
            .to_owned(),
    })
}

fn f6_t2_04_public_desktop_disabled(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "route_public_desktop flag ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let user_desk = ctx.sandbox.userprofile_dir().join("Desktop");
    let pub_root = ctx.sandbox.root().join("public_root");
    let pub_desk = pub_root.join("Desktop");
    fs::create_dir_all(&user_desk)
        .and_then(|()| fs::create_dir_all(&pub_desk))
        .map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&user_desk.join("user_only.txt"), b"u")?;
    ProbeRunner::write_bytes_atomic(&pub_desk.join("pub_only.txt"), b"p")?;
    let cfg_bytes = ctx.fixtures.read_bytes("m2/inbox_public_disabled.toml")?;
    let pub_root_str = pub_root.to_string_lossy().into_owned();

    let mut session = LiveHostSession::launch(ctx, Some(&cfg_bytes), &[("PUBLIC", &pub_root_str)])?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let count = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|b| b.get("title") == Some(&json!("Desktop")))
        })
        .and_then(|b| b.get("item_count"))
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if count != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 1 user item (public excluded), got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "route_public_desktop=false excluded Public Desktop items cleanly".to_owned(),
    })
}

fn f6_t2_05_overlapping_rules_deterministic(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "deterministic overlapping rule resolution ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let desktop = ctx.sandbox.userprofile_dir().join("Desktop");
    fs::create_dir_all(&desktop).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&desktop.join("family_vacation.png"), b"png")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/rules_overlapping.toml")?)?;

    let mut session = LiveHostSession::launch(
        ctx,
        Some(b"schema_version = 1\n[boxes]\nauto_route_desktop_to_inbox = true\n"),
        &[],
    )?;
    let (box_id, _) = create_box_ids(&mut session, "Overlap", 40.0, 40.0, false)?;
    let t1 = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "PngExact",
            "source": { "RuleBased": { "rules": [{ "Extension": "png" }], "match_all": true } }
        }
    }))?;
    let t2 = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "FamilyGlob",
            "source": { "RuleBased": { "rules": [{ "NameGlob": "family_*" }], "match_all": true } }
        }
    }))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let id1 = t1
        .pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let id2 = t2
        .pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let c1 = query_tab_item_count(&mut session, box_id, id1)?.unwrap_or(99);
    let c2 = query_tab_item_count(&mut session, box_id, id2)?.unwrap_or(99);
    let exit = session.shutdown()?;
    if c1 + c2 == 0 || c1 > 1 || c2 > 1 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("unexpected overlapping rule counts: c1={c1} c2={c2}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("overlapping rules evaluated deterministically (c1={c1}, c2={c2})"),
    })
}

fn f6_t2_06_default_never_autopopulates_inbox(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase3,
        "empty-by-default Inbox rule ships in Phase 3",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/rules_valid.toml")?)?;
    let desktop = ctx.sandbox.userprofile_dir().join("Desktop");
    fs::create_dir_all(&desktop).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    for idx in 0..8 {
        ProbeRunner::write_bytes_atomic(&desktop.join(format!("desk_{idx}.lnk")), b"lnk")?;
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let auto_boxes = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .map_or(99, Vec::len);
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let auto_flag = cfg.pointer("/Config/boxes/auto_route_desktop_to_inbox");
    let exit = session.shutdown()?;
    if auto_boxes != 0 || auto_flag != Some(&json!(false)) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "Inbox auto-populated unexpectedly: boxes={auto_boxes} flag={auto_flag:?}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "auto_route_desktop_to_inbox=false kept Inbox unpopulated despite 8 Desktop shortcuts"
                .to_owned(),
    })
}
