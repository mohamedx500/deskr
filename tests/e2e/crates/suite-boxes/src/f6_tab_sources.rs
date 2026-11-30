//! F6: Tab Sources (Manual, Folder Portal, Rule-Based) & Opt-In Inbox (Tier 1 tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::{add_portal_tab, create_box_ids, query_tab_item_count};
use crate::f6_tab_sources_t2;
use crate::helpers::default_valid_config_toml;

/// Registers all `F6` Tier 1 and Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f6_tab_sources_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F6-T1-01",
        title: "Manual tab starts empty and stays isolated from Desktop disk additions",
        feature: FeatureId::F6,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/rules_valid.toml"],
        run: f6_t1_01_manual_tab_isolation,
    },
    TestCase {
        id: "F6-T1-02",
        title: "Folder Portal tab syncs live create, rename, extension filter, and recursion",
        feature: FeatureId::F6,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/portal_valid.toml"],
        run: f6_t1_02_folder_portal_live_sync,
    },
    TestCase {
        id: "F6-T1-03",
        title: "Rule-based canonical Pictures and Videos tabs classify mixed desktop corpus",
        feature: FeatureId::F6,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/rules_valid.toml"],
        run: f6_t1_03_pictures_videos_rules,
    },
    TestCase {
        id: "F6-T1-04",
        title: "Rule predicates match name pattern and file size bounds accurately",
        feature: FeatureId::F6,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/rules_valid.toml"],
        run: f6_t1_04_rule_pattern_size_date,
    },
    TestCase {
        id: "F6-T1-05",
        title: "Opt-in Desktop and Public Desktop inbox routing populates target box",
        feature: FeatureId::F6,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/inbox_public_desktop.toml"],
        run: f6_t1_05_inbox_public_desktop_routing,
    },
    TestCase {
        id: "F6-T1-06",
        title: "Multi-tab lifecycle (AddTab, SetActiveTab, RemoveTab) records auto-snapshot",
        feature: FeatureId::F6,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/portal_valid.toml"],
        run: f6_t1_06_multi_tab_lifecycle,
    },
];

fn f6_t1_01_manual_tab_isolation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "manual tab isolation ships in Phase 1")
    {
        return Ok(skip);
    }
    let dir = ctx.sandbox.userprofile_dir().join("Desktop");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("create desktop: {e}")))?;
    ProbeRunner::write_bytes_atomic(&dir.join("one.txt"), b"1")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/rules_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, tab_id) = create_box_ids(&mut session, "ManualWork", 40.0, 40.0, false)?;
    ProbeRunner::write_bytes_atomic(&dir.join("untracked_two.txt"), b"2")?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let box_len = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let exit = session.shutdown()?;
    if count != Some(0) || box_len != 1 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("manual tab was polluted: count={count:?} box_len={box_len}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "manual tab stayed at 0 items and ignored untracked Desktop files".to_owned(),
    })
}

fn f6_t1_02_folder_portal_live_sync(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "Folder Portal sync ships in Phase 1")
    {
        return Ok(skip);
    }
    let portal = ctx.sandbox.root().join("portal_src");
    let nested = portal.join("nested");
    fs::create_dir_all(&nested).map_err(|e| HarnessError::Probe(format!("create portal: {e}")))?;
    let mod_rs = nested.join("mod.rs");
    let lib_rs = nested.join("lib.rs");
    ProbeRunner::write_bytes_atomic(&mod_rs, b"fn ok() {}")?;
    ProbeRunner::write_bytes_atomic(&nested.join("ignored.tmp"), b"skip")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/portal_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "CodePortal", 50.0, 50.0, false)?;
    let tab_id = add_portal_tab(
        &mut session,
        box_id,
        "RustSrc",
        &portal,
        true,
        &["*.rs"],
        &["*.tmp"],
    )?;
    let c1 = query_tab_item_count(&mut session, box_id, tab_id)?;
    fs::rename(&mod_rs, &lib_rs).map_err(|e| HarnessError::Probe(format!("rename: {e}")))?;
    ProbeRunner::write_bytes_atomic(&portal.join("main.rs"), b"fn main() {}")?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let c2 = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if c1 != Some(1) || c2 != Some(2) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected c1=1 (*.rs), c2=2 after add+rename, got c1={c1:?} c2={c2:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "recursive FolderPortal filtered *.rs (1 -> 2) and ignored *.tmp".to_owned(),
    })
}

fn f6_t1_03_pictures_videos_rules(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "canonical Pictures + Videos rule tabs ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let desktop = ctx.sandbox.userprofile_dir().join("Desktop");
    fs::create_dir_all(&desktop).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    for name in ["pic.png", "photo.jpg", "clip.mp4", "movie.mkv", "note.txt"] {
        ProbeRunner::write_bytes_atomic(&desktop.join(name), b"corpus")?;
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/rules_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let preset = session.pipe.request_json(json!({
        "ApplyFirstRunPreset": {
            "auto_organize": true,
            "theme_mode": "dark",
            "locale": "en"
        }
    }))?;
    ProbeRunner::write_bytes_atomic(
        &session.data_dir.join("config.toml"),
        b"schema_version = 1\n[general]\nfirst_run_completed = true\n[boxes]\nauto_route_desktop_to_inbox = true\ninbox_box_name = \"Inbox\"\n",
    )?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let media_id = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|b| b.get("title") == Some(&json!("Media"))))
        .and_then(|b| b.get("id"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": media_id }))?;
    let counts: Vec<u64> = details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .map(|tabs| {
            tabs.iter()
                .filter_map(|t| t.get("item_count").and_then(Value::as_u64))
                .collect()
        })
        .unwrap_or_default();
    let exit = session.shutdown()?;
    if preset != json!("Ack") || counts != vec![2, 2] || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Media [Pictures=2, Videos=2], got {counts:?} ({details})"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "canonical Media Pictures(2) and Videos(2) rule tabs classified corpus".to_owned(),
    })
}

fn f6_t1_04_rule_pattern_size_date(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "rule pattern/size/date predicates ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let desktop = ctx.sandbox.userprofile_dir().join("Desktop");
    fs::create_dir_all(&desktop).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&desktop.join("report_2026.pdf"), &vec![b'x'; 4096])?;
    ProbeRunner::write_bytes_atomic(&desktop.join("report_tiny.pdf"), b"hi")?;
    ProbeRunner::write_bytes_atomic(&desktop.join("other_big.pdf"), &vec![b'y'; 4096])?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/rules_valid.toml")?)?;

    let mut session = LiveHostSession::launch(
        ctx,
        Some(b"schema_version = 1\n[boxes]\nauto_route_desktop_to_inbox = true\n"),
        &[],
    )?;
    let (box_id, _) = create_box_ids(&mut session, "Reports", 60.0, 60.0, false)?;
    let tab = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "BigReports",
            "source": {
                "RuleBased": {
                    "rules": [
                        { "NameGlob": "report_*" },
                        { "SizeAtLeast": 1024 }
                    ],
                    "match_all": true
                }
            }
        }
    }))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let tab_id = tab
        .pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 1 matching report_2026.pdf, got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "RuleBased NameGlob + SizeAtLeast(1024) matched strictly 1 file".to_owned(),
    })
}

fn f6_t1_05_inbox_public_desktop_routing(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Desktop and Public Desktop inbox routing ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let user_desk = ctx.sandbox.userprofile_dir().join("Desktop");
    let pub_root = ctx.sandbox.root().join("public_root");
    let pub_desk = pub_root.join("Desktop");
    fs::create_dir_all(&user_desk)
        .and_then(|()| fs::create_dir_all(&pub_desk))
        .map_err(|e| HarnessError::Probe(format!("mkdir inbox dirs: {e}")))?;
    ProbeRunner::write_bytes_atomic(&user_desk.join("u_new.txt"), b"u")?;
    ProbeRunner::write_bytes_atomic(&pub_desk.join("p_new.txt"), b"p")?;
    let cfg_bytes = ctx.fixtures.read_bytes("m2/inbox_public_desktop.toml")?;
    let pub_root_str = pub_root.to_string_lossy().into_owned();

    let mut session = LiveHostSession::launch(ctx, Some(&cfg_bytes), &[("PUBLIC", &pub_root_str)])?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let item_count = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|b| b.get("title") == Some(&json!("Desktop")))
        })
        .and_then(|b| b.get("item_count"))
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if item_count != Some(2) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "expected 2 routed items (user + public), got {item_count:?} ({boxes})"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "opt-in auto_route_desktop_to_inbox + route_public_desktop routed 2 items"
            .to_owned(),
    })
}

fn f6_t1_06_multi_tab_lifecycle(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "multi-tab lifecycle ships in Phase 1")
    {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/portal_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, tab1) = create_box_ids(&mut session, "MultiTab", 44.0, 44.0, false)?;
    let add = session.pipe.request_json(json!({
        "AddTab": { "box_id": box_id, "name": "Second", "source": "Manual" }
    }))?;
    let tab2 = add
        .pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let sw = session.pipe.request_json(json!({
        "SetActiveTab": { "box_id": box_id, "tab_id": tab2 }
    }))?;
    let rm = session.pipe.request_json(json!({
        "RemoveTab": { "box_id": box_id, "tab_id": tab2 }
    }))?;
    let snaps = session.pipe.request_json(json!("ListSnapshots"))?;
    let has_auto = snaps
        .get("Snapshots")
        .and_then(Value::as_array)
        .is_some_and(|s| !s.is_empty());
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let active = details
        .pointer("/BoxDetails/active_tab")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if sw != json!("Ack")
        || rm != json!("Ack")
        || !has_auto
        || active != Some(tab1)
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("multi-tab lifecycle mismatch: sw={sw} rm={rm} active={active:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "AddTab, SetActiveTab, and RemoveTab updated active_tab and saved auto-snapshot"
            .to_owned(),
    })
}
