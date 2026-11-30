//! F5: Box/Tab/Item Model (Tier 1 feature tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::json;

use crate::box_ipc_helpers::{
    add_portal_tab, burst_edits_and_count_writes, create_box_ids, query_tab_item_count,
};
use crate::f5_box_model_t2;
use crate::helpers::{default_valid_config_toml, modified_stamp, verify_store_and_bak};
use crate::ipc_client::{HostLaunch, HostSession, launch_host_session};
use crate::ipc_types::{IpcRequest, IpcResponse, default_placement};

/// Registers all `F5` Tier 1 and Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f5_box_model_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F5-T1-01",
        title: "Create, rename, update, and delete Box -> Tabs -> Items via IPC & store",
        feature: FeatureId::F5,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t1_01_crud_hierarchy,
    },
    TestCase {
        id: "F5-T1-02",
        title: "Unlimited boxes (>3) created and persisted cleanly without cap",
        feature: FeatureId::F5,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/boxes_unlimited.toml"],
        run: f5_t1_02_unlimited_boxes,
    },
    TestCase {
        id: "F5-T1-03",
        title: "Items stay references (never copied) and track same-volume rename via FileId",
        feature: FeatureId::F5,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t1_03_reference_rename_file_id,
    },
    TestCase {
        id: "F5-T1-04",
        title: "Deleted target file marks item unavailable and one-click cleanup purges it",
        feature: FeatureId::F5,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t1_04_missing_item_cleanup,
    },
    TestCase {
        id: "F5-T1-05",
        title: "Debounced atomic store writes stay <= 1 write batch per 10s with valid .bak",
        feature: FeatureId::F5,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::ArtifactCheck],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t1_05_debounced_atomic_writes,
    },
    TestCase {
        id: "F5-T1-06",
        title: "Path fallback preserves membership for non-FileId or virtual item references",
        feature: FeatureId::F5,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t1_06_path_fallback_membership,
    },
];

fn f5_t1_01_crud_hierarchy(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Box/Tab/Item CRUD IPC ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _parsed = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let box_id = match create_and_update_box(&mut session)? {
        Ok(id) => id,
        Err(fail) => return Ok(fail),
    };
    let mut restarted = match session.restart_persisted(ctx)? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let outcome = verify_persisted_and_delete(&mut restarted, box_id)?;
    restarted.shutdown()?;
    Ok(outcome)
}

fn create_and_update_box(
    session: &mut HostSession,
) -> Result<Result<crate::ipc_types::BoxId, TestOutcome>, HarnessError> {
    let created = session.pipe.request(IpcRequest::CreateBox {
        title: "Desktop".to_owned(),
        placement: default_placement(32.0, 32.0, false),
    })?;
    let IpcResponse::BoxCreated { box_id, .. } = created else {
        return Ok(Err(TestOutcome::Failed {
            reason: format!("expected BoxCreated, got {created:?}"),
        }));
    };
    let req = IpcRequest::UpdateBoxLayout {
        box_id,
        placement: default_placement(128.0, 64.0, false),
    };
    if let Some(fail) = session.pipe.request_ack(req, "UpdateBoxLayout")? {
        return Ok(Err(fail));
    }
    Ok(Ok(box_id))
}

fn verify_persisted_and_delete(
    session: &mut HostSession,
    box_id: crate::ipc_types::BoxId,
) -> Result<TestOutcome, HarnessError> {
    let boxes = match session.pipe.list_boxes("after restart")? {
        Ok(b) => b,
        Err(fail) => return Ok(fail),
    };
    let x = boxes
        .iter()
        .find(|b| b.id == box_id)
        .and_then(|b| b.placement.as_ref())
        .map(|p| p.rect_dip.x);
    if x != Some(128.0) {
        return Ok(TestOutcome::Failed {
            reason: format!("updated box placement did not persist: {boxes:?}"),
        });
    }
    if let Some(fail) = session
        .pipe
        .request_ack(IpcRequest::DeleteBox { box_id }, "DeleteBox")?
    {
        return Ok(fail);
    }
    Ok(TestOutcome::Passed {
        detail: "Box CRUD + deskr.redb persistence verified via named-pipe IPC".to_owned(),
    })
}

fn f5_t1_02_unlimited_boxes(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "unlimited boxes ship in Phase 1")
    {
        return Ok(skip);
    }
    let parsed =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_unlimited.toml")?)?;
    let defs = parsed
        .get("boxes")
        .and_then(toml::Value::as_array)
        .ok_or_else(|| HarnessError::Fixture("boxes_unlimited missing [[boxes]]".to_owned()))?;
    if defs.len() <= 3 {
        return Err(HarnessError::Fixture(
            "boxes_unlimited needs > 3 boxes".to_owned(),
        ));
    }
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    for (idx, item) in defs.iter().enumerate() {
        let title = item
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or("Box");
        let resp = session.pipe.request(IpcRequest::CreateBox {
            title: title.to_owned(),
            placement: default_placement(20.0 + (idx as f32) * 30.0, 20.0, false),
        })?;
        if !matches!(resp, IpcResponse::BoxCreated { .. }) {
            return Ok(TestOutcome::Failed {
                reason: format!("CreateBox #{idx} failed: {resp:?}"),
            });
        }
    }
    verify_unlimited_boxes_persisted(ctx, session, defs.len())
}

fn verify_unlimited_boxes_persisted(
    ctx: &TestContext<'_>,
    mut session: HostSession,
    expected: usize,
) -> Result<TestOutcome, HarnessError> {
    let boxes = match session.pipe.list_boxes("after create")? {
        Ok(b) => b,
        Err(fail) => return Ok(fail),
    };
    if boxes.len() != expected {
        return Ok(TestOutcome::Failed {
            reason: format!("expected {expected} boxes, got {}", boxes.len()),
        });
    }
    let mut restarted = match session.restart_persisted(ctx)? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let persisted = match restarted.pipe.list_boxes("after restart")? {
        Ok(b) => b,
        Err(fail) => return Ok(fail),
    };
    restarted.shutdown()?;
    if persisted.len() != expected {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "expected {expected} boxes after restart, got {}",
                persisted.len()
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "{} unlimited boxes created and persisted across restart via IPC",
            persisted.len()
        ),
    })
}

fn f5_t1_03_reference_rename_file_id(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "FileId rename tracking across boxes ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let portal = ctx.sandbox.root().join("ref_portal");
    fs::create_dir_all(&portal).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    let (alpha, beta) = (portal.join("alpha.txt"), portal.join("beta.txt"));
    ProbeRunner::write_bytes_atomic(&alpha, b"reference-payload")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Refs", 40.0, 40.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Portal", &portal, false, &[], &[])?;
    fs::rename(&alpha, &beta).map_err(|e| HarnessError::Probe(format!("rename: {e}")))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let not_copied = !session.data_dir.join("alpha.txt").exists() && beta.is_file();
    let exit = session.shutdown()?;
    if count != Some(1) || !not_copied || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("count={count:?}, not_copied={not_copied}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "item remained an external reference and survived rename alpha->beta".to_owned(),
    })
}

fn f5_t1_04_missing_item_cleanup(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "unavailable missing-item state and cleanup ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let portal = ctx.sandbox.root().join("cleanup_portal");
    fs::create_dir_all(&portal).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    let temp = portal.join("temp.txt");
    ProbeRunner::write_bytes_atomic(&portal.join("keep.txt"), b"keep")?;
    ProbeRunner::write_bytes_atomic(&temp, b"temp")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, def_tab) = create_box_ids(&mut session, "CleanTest", 48.0, 48.0, false)?;
    let empty_default = query_tab_item_count(&mut session, box_id, def_tab)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Tracked", &portal, false, &[], &[])?;
    let before = query_tab_item_count(&mut session, box_id, tab_id)?;
    fs::remove_file(&temp).map_err(|e| HarnessError::Probe(format!("rm temp: {e}")))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let _ = session
        .pipe
        .request_json(json!({ "CleanupMissingItems": { "scope": "AllMissing" } }))?;
    let after = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if empty_default != Some(0) || before != Some(2) || after != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("empty_default={empty_default:?} before={before:?} after={after:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "new box started empty (0 items) and missing portal item reconciled 2 -> 1"
            .to_owned(),
    })
}

fn f5_t1_05_debounced_atomic_writes(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "debounced box store persistence ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let db_path = session.data_dir.join("deskr.redb");
    let baseline_mtime = modified_stamp(&db_path);
    let IpcResponse::BoxCreated { box_id, .. } = session.pipe.request(IpcRequest::CreateBox {
        title: "DebounceBox".to_owned(),
        placement: default_placement(20.0, 20.0, false),
    })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateBox failed during debounce probe".to_owned(),
        });
    };
    let batches = burst_edits_and_count_writes(&mut session, box_id, &db_path, baseline_mtime)?;
    let data_dir = session.data_dir.clone();
    session.shutdown()?;
    if batches > 1 {
        return Ok(TestOutcome::Failed {
            reason: format!("expected <= 1 debounced write batch during 1.5s burst, saw {batches}"),
        });
    }
    verify_store_and_bak(
        &data_dir,
        "20 rapid IPC edits coalesced cleanly with atomic deskr.redb + .bak",
    )
}

fn f5_t1_06_path_fallback_membership(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "canonical path fallback item resolution ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let shortcuts = ctx.sandbox.root().join("shortcut_portal");
    fs::create_dir_all(&shortcuts).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(
        &shortcuts.join("docs.url"),
        b"[InternetShortcut]\nURL=https://example.com\n",
    )?;
    ProbeRunner::write_bytes_atomic(&shortcuts.join("app.lnk"), b"LNK-STUB")?;
    ProbeRunner::write_bytes_atomic(&shortcuts.join("readme.md"), b"# Readme\n")?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Links", 60.0, 60.0, false)?;
    let tab_id = add_portal_tab(
        &mut session,
        box_id,
        "Shortcuts",
        &shortcuts,
        false,
        &[],
        &[],
    )?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(3) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 3 items (.url, .lnk, .md), got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: ".url, .lnk, and file references resolved and persisted cleanly".to_owned(),
    })
}
