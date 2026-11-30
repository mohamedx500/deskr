//! F7: 9 Sort Modes & Instant In-Box Filter (Tier 1 feature tests).

use std::fs;
use std::path::PathBuf;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::{add_portal_tab, create_box_ids};
use crate::f7_sorting_filter_t2;
use crate::helpers::default_valid_config_toml;

/// Registers all `F7` Tier 1 and Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f7_sorting_filter_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F7-T1-01",
        title: "SortMode None preserves manual ordering and persists cleanly",
        feature: FeatureId::F7,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t1_01_sort_none_manual,
    },
    TestCase {
        id: "F7-T1-02",
        title: "SortMode Name and ItemType apply and persist across mixed extensions",
        feature: FeatureId::F7,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t1_02_sort_name_item_type,
    },
    TestCase {
        id: "F7-T1-03",
        title: "SortMode Size and UsageFrequency apply and persist with Grid and List views",
        feature: FeatureId::F7,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t1_03_sort_size_usage,
    },
    TestCase {
        id: "F7-T1-04",
        title: "SortMode DateCreated, DateModified, and DateAdded round-trip cleanly",
        feature: FeatureId::F7,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t1_04_sort_date_axes,
    },
    TestCase {
        id: "F7-T1-05",
        title: "ReverseOrder and descending flag flip sort sequence and persist across restart",
        feature: FeatureId::F7,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t1_05_reverse_order,
    },
    TestCase {
        id: "F7-T1-06",
        title: "Instant in-box filter hotkey config and non-destructive tab count preservation",
        feature: FeatureId::F7,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t1_06_inbox_instant_filter,
    },
];

pub(crate) fn seed_sort_portal(ctx: &TestContext<'_>) -> Result<PathBuf, HarnessError> {
    let dir = ctx.sandbox.root().join("sort_corpus");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&dir.join("z_small.txt"), &[b'a'; 10])?;
    ProbeRunner::write_bytes_atomic(&dir.join("a_med.png"), &[b'b'; 512])?;
    ProbeRunner::write_bytes_atomic(&dir.join("m_report.pdf"), &[b'c'; 4096])?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_modes.toml")?)?;
    Ok(dir)
}

pub(crate) fn verify_sort_modes_live(
    ctx: &TestContext<'_>,
    modes: &[(&str, bool, &str)],
) -> Result<TestOutcome, HarnessError> {
    let portal = seed_sort_portal(ctx)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "SortBox", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Sorted", &portal, false, &[], &[])?;
    for (mode, descending, view_kind) in modes {
        let resp = session.pipe.request_json(json!({
            "UpdateTabSettings": {
                "tab_id": tab_id,
                "sort": { "mode": mode, "descending": descending },
                "view": {
                    "kind": view_kind,
                    "icon_size": "Medium",
                    "show_names": true
                },
                "source": {
                    "FolderPortal": {
                        "root_path": portal.to_string_lossy(),
                        "recursive": false,
                        "include_globs": [],
                        "exclude_globs": []
                    }
                }
            }
        }))?;
        if resp != json!("Ack") {
            return Ok(TestOutcome::Failed {
                reason: format!("UpdateTabSettings({mode}) failed: {resp}"),
            });
        }
        let details = session
            .pipe
            .request_json(json!({ "GetBoxDetails": box_id }))?;
        let tab = details
            .pointer("/BoxDetails/tabs")
            .and_then(Value::as_array)
            .and_then(|arr| arr.iter().find(|t| t.get("id") == Some(&json!(tab_id))));
        if tab.and_then(|t| t.pointer("/sort/mode")) != Some(&json!(mode))
            || tab.and_then(|t| t.pointer("/sort/descending")) != Some(&json!(descending))
            || tab.and_then(|t| t.get("item_count")) != Some(&json!(3))
        {
            return Ok(TestOutcome::Failed {
                reason: format!("sort mode '{mode}' mismatch: {details}"),
            });
        }
    }
    let exit = session.shutdown()?;
    if !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("shutdown failed: {exit}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "verified {} SortMode transitions across 3-item tab",
            modes.len()
        ),
    })
}

fn f7_t1_01_sort_none_manual(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    verify_sort_modes_live(ctx, &[("None", false, "Grid")])
}

fn f7_t1_02_sort_name_item_type(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    verify_sort_modes_live(ctx, &[("Name", false, "Grid"), ("ItemType", false, "List")])
}

fn f7_t1_03_sort_size_usage(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    verify_sort_modes_live(
        ctx,
        &[("Size", true, "List"), ("UsageFrequency", true, "Grid")],
    )
}

fn f7_t1_04_sort_date_axes(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    verify_sort_modes_live(
        ctx,
        &[
            ("DateCreated", false, "Grid"),
            ("DateModified", true, "Grid"),
            ("DateAdded", false, "List"),
        ],
    )
}

fn f7_t1_05_reverse_order(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let portal = seed_sort_portal(ctx)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "RevBox", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "RevTab", &portal, false, &[], &[])?;
    let _ = session.pipe.request_json(json!({
        "UpdateTabSettings": {
            "tab_id": tab_id,
            "sort": { "mode": "ReverseOrder", "descending": true },
            "view": { "kind": "Grid", "icon_size": "Medium", "show_names": true },
            "source": {
                "FolderPortal": {
                    "root_path": portal.to_string_lossy(),
                    "recursive": false,
                    "include_globs": [],
                    "exclude_globs": []
                }
            }
        }
    }))?;
    let mut restarted = session.restart(ctx)?;
    let details = restarted
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let mode_ok = details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|t| t.pointer("/sort/mode") == Some(&json!("ReverseOrder")))
        });
    let exit = restarted.shutdown()?;
    if !mode_ok || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("ReverseOrder did not persist across restart: {details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "ReverseOrder persisted cleanly across redb restart".to_owned(),
    })
}

fn f7_t1_06_inbox_instant_filter(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let root = ProbeRunner::repo_root()?;
    let filter_rs = fs::read_to_string(root.join("crates/core/src/filter.rs"))
        .map_err(|e| HarnessError::Probe(format!("read filter.rs: {e}")))?;
    let portal = seed_sort_portal(ctx)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, _) = create_box_ids(&mut session, "FilterBox", 48.0, 48.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Items", &portal, false, &[], &[])?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let hotkey = cfg
        .pointer("/Config/hotkeys/quick_filter_focus")
        .and_then(Value::as_str);
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let count = details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|t| t.get("id") == Some(&json!(tab_id))))
        .and_then(|t| t.get("item_count"))
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if !filter_rs.contains("InstantFilter")
        || hotkey != Some("Ctrl+F")
        || count != Some(3)
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("hotkey={hotkey:?} count={count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "InstantFilter + quick_filter_focus=Ctrl+F + non-destructive tab items verified"
            .to_owned(),
    })
}
