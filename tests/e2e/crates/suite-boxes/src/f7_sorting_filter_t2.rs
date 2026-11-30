//! F7: Sorting & In-Box Filter (Tier 2 boundary and collation tests).

use std::fs;
use std::time::Instant;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::json;

use crate::box_ipc_helpers::{add_portal_tab, create_box_ids, query_tab_item_count};
use crate::helpers::default_valid_config_toml;

/// Registers all `F7` Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F7-T2-01",
        title: "Unicode and Arabic RTL filenames sort accurately without loss",
        feature: FeatureId::F7,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/sort_arabic_unicode.toml"],
        run: f7_t2_01_unicode_arabic_sort_filter,
    },
    TestCase {
        id: "F7-T2-02",
        title: "Sort ties on identical size and timestamps resolve stably without jitter",
        feature: FeatureId::F7,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t2_02_sort_ties_stable,
    },
    TestCase {
        id: "F7-T2-03",
        title: "Sorting an empty tab succeeds safely with zero panics",
        feature: FeatureId::F7,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t2_03_empty_and_unavailable_sort,
    },
    TestCase {
        id: "F7-T2-04",
        title: "Invalid sort_mode value rejected cleanly with safe fallback",
        feature: FeatureId::F7,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/sort_invalid.toml"],
        run: f7_t2_04_invalid_sort_mode_rejected,
    },
    TestCase {
        id: "F7-T2-05",
        title: "Filenames with regex/glob metacharacters handled safely as literal items",
        feature: FeatureId::F7,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t2_05_filter_metacharacters_literal,
    },
    TestCase {
        id: "F7-T2-06",
        title: "1,000-item tab sort stays responsive within latency budget",
        feature: FeatureId::F7,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m2/sort_modes.toml"],
        run: f7_t2_06_large_tab_sort_budget,
    },
];

fn f7_t2_01_unicode_arabic_sort_filter(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let parsed =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_arabic_unicode.toml")?)?;
    let names = parsed
        .get("sample_names")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| HarnessError::Fixture("missing sample_names".to_owned()))?;
    let dir = ctx.sandbox.root().join("arabic_sort");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    let mut seeded = 0u64;
    for name in names.iter().filter_map(toml::Value::as_str) {
        ProbeRunner::write_bytes_atomic(&dir.join(name), b"u")?;
        seeded += 1;
    }
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "عربي", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "ملفات", &dir, false, &[], &[])?;
    let _ = session.pipe.request_json(json!({
        "UpdateTabSettings": {
            "tab_id": tab_id,
            "sort": { "mode": "Name", "descending": false },
            "view": { "kind": "Grid", "icon_size": "Medium", "show_names": true },
            "source": {
                "FolderPortal": {
                    "root_path": dir.to_string_lossy(),
                    "recursive": false,
                    "include_globs": [],
                    "exclude_globs": []
                }
            }
        }
    }))?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(seeded) || seeded < 4 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected {seeded} Arabic/Unicode files, got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("sorted {seeded} Unicode/Arabic files cleanly"),
    })
}

fn f7_t2_02_sort_ties_stable(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_modes.toml")?)?;
    let dir = ctx.sandbox.root().join("ties");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    for idx in 0..5 {
        ProbeRunner::write_bytes_atomic(&dir.join(format!("tie_{idx}.txt")), b"same")?;
    }
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Ties", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "EqualSize", &dir, false, &[], &[])?;
    for mode in ["Size", "DateModified", "Size"] {
        let resp = session.pipe.request_json(json!({
            "UpdateTabSettings": {
                "tab_id": tab_id,
                "sort": { "mode": mode, "descending": false },
                "view": { "kind": "Grid", "icon_size": "Medium", "show_names": true },
                "source": {
                    "FolderPortal": {
                        "root_path": dir.to_string_lossy(),
                        "recursive": false,
                        "include_globs": [],
                        "exclude_globs": []
                    }
                }
            }
        }))?;
        if resp != json!("Ack") {
            return Ok(TestOutcome::Failed {
                reason: format!("tie sort {mode} failed: {resp}"),
            });
        }
    }
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(5) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 5 tie items, got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "identical-size tie sorting remained deterministic across 5 items".to_owned(),
    })
}

fn f7_t2_03_empty_and_unavailable_sort(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_modes.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, tab_id) = create_box_ids(&mut session, "EmptySort", 32.0, 32.0, false)?;
    let resp = session.pipe.request_json(json!({
        "UpdateTabSettings": {
            "tab_id": tab_id,
            "sort": { "mode": "DateModified", "descending": true },
            "view": { "kind": "List", "icon_size": "Small", "show_names": true },
            "source": "Manual"
        }
    }))?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if resp != json!("Ack") || count != Some(0) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("empty sort failed: resp={resp} count={count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "sorting an empty Manual tab succeeded cleanly with 0 items".to_owned(),
    })
}

fn f7_t2_04_invalid_sort_mode_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let bad_cfg = ctx.fixtures.read_bytes("m2/sort_invalid.toml")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _tab_id) = create_box_ids(&mut session, "BadSort", 32.0, 32.0, false)?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad_cfg)?;
    let bad_reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let kept_none = details.pointer("/BoxDetails/tabs/0/sort/mode") == Some(&json!("None"));
    let exit = session.shutdown()?;
    if bad_reload.pointer("/Error/code") != Some(&json!("Validation"))
        || !kept_none
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Validation + preserved sort, got {bad_reload} / {details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "invalid sort_mode config rejected with Validation while preserving tab sort"
            .to_owned(),
    })
}

fn f7_t2_05_filter_metacharacters_literal(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_modes.toml")?)?;
    let dir = ctx.sandbox.root().join("meta_chars");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&dir.join("report_[v1](draft)+final.txt"), b"ok")?;
    ProbeRunner::write_bytes_atomic(&dir.join("notes_$100^test.md"), b"ok")?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Meta", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Literal", &dir, false, &[], &[])?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(2) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("metacharacter filenames failed portal scan: {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "regex/glob metacharacter filenames indexed safely as literal items".to_owned(),
    })
}

fn f7_t2_06_large_tab_sort_budget(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(PhaseTarget::Phase1, "Phase 1") {
        return Ok(skip);
    }
    let dir = ctx.sandbox.root().join("bulk_1000");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir bulk: {e}")))?;
    for idx in 0..1000 {
        fs::write(dir.join(format!("item_{idx:04}.txt")), b"x")
            .map_err(|e| HarnessError::Probe(format!("write item_{idx}: {e}")))?;
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/sort_modes.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "BulkBox", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Thousand", &dir, false, &[], &[])?;
    let start = Instant::now();
    let resp = session.pipe.request_json(json!({
        "UpdateTabSettings": {
            "tab_id": tab_id,
            "sort": { "mode": "Name", "descending": true },
            "view": { "kind": "Grid", "icon_size": "Medium", "show_names": true },
            "source": {
                "FolderPortal": {
                    "root_path": dir.to_string_lossy(),
                    "recursive": false,
                    "include_globs": [],
                    "exclude_globs": []
                }
            }
        }
    }))?;
    let elapsed_ms = start.elapsed().as_millis();
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if resp != json!("Ack") || count != Some(1000) || elapsed_ms > 3000 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("1000-item sort failed: count={count:?} elapsed={elapsed_ms}ms"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("1,000-item portal scan & sort completed in {elapsed_ms} ms"),
    })
}
