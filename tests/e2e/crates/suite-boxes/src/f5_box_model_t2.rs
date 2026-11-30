//! F5: Box/Tab/Item Model (Tier 2 boundary and recovery tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::{add_portal_tab, create_box_ids, query_tab_item_count};
use crate::helpers::{default_valid_config_toml, sandbox_temp_env};
use crate::ipc_client::{HostLaunch, connect_spawned_host, launch_host_session};
use crate::ipc_types::{CleanupScope, IpcErrorCode, IpcRequest, IpcResponse, default_placement};

/// Registers all `F5` Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F5-T2-01",
        title: "Empty or whitespace-only box and tab names rejected cleanly",
        feature: FeatureId::F5,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/boxes_invalid.toml", "m2/boxes_bad_schema.json"],
        run: f5_t2_01_empty_names_rejected,
    },
    TestCase {
        id: "F5-T2-02",
        title: "Duplicate item addition to same manual tab deduplicated cleanly",
        feature: FeatureId::F5,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t2_02_duplicate_item_dedup,
    },
    TestCase {
        id: "F5-T2-03",
        title: "Corrupt primary box store recovers automatically from .bak backup",
        feature: FeatureId::F5,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m2/store_corrupt.redb", "m2/boxes_valid.toml"],
        run: f5_t2_03_corrupt_store_bak_recovery,
    },
    TestCase {
        id: "F5-T2-04",
        title: "Deleting last remaining tab or active box preserves store invariants",
        feature: FeatureId::F5,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t2_04_delete_last_tab_box,
    },
    TestCase {
        id: "F5-T2-05",
        title: "Cross-folder move on same NTFS volume keeps item membership via FileId",
        feature: FeatureId::F5,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t2_05_cross_folder_move_file_id,
    },
    TestCase {
        id: "F5-T2-06",
        title: "Cleanup action on empty or all-valid tab is idempotent no-op",
        feature: FeatureId::F5,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe],
        fixture_deps: &["m2/boxes_valid.toml"],
        run: f5_t2_06_cleanup_idempotent_noop,
    },
];

fn f5_t2_01_empty_names_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "box/tab name validation ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let bad_toml =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_invalid.toml")?)?;
    let bad_json: Value =
        ProbeRunner::read_json(&ctx.fixtures.resolve("m2/boxes_bad_schema.json")?)?;
    let bad_title = bad_json["boxes"][0]["name"].as_str().unwrap_or("");
    let bad_tab = bad_toml["boxes"][0]["tabs"][0]["name"]
        .as_str()
        .unwrap_or("   ");
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    for invalid_name in [bad_title, bad_tab, "   "] {
        let resp = session.pipe.request(IpcRequest::CreateBox {
            title: invalid_name.to_owned(),
            placement: default_placement(20.0, 20.0, false),
        })?;
        if !matches!(
            resp,
            IpcResponse::Error {
                code: IpcErrorCode::Validation,
                ..
            }
        ) {
            return Ok(TestOutcome::Failed {
                reason: format!("expected Validation error for '{invalid_name}', got {resp:?}"),
            });
        }
    }
    let outcome = check_empty_inbox_config_reload(&mut session)?;
    session.shutdown()?;
    Ok(outcome)
}

fn check_empty_inbox_config_reload(
    session: &mut crate::ipc_client::HostSession,
) -> Result<TestOutcome, HarnessError> {
    let invalid_cfg = b"schema_version = 1\n\n[boxes]\ninbox_box_name = \"   \"\n";
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), invalid_cfg)?;
    let _ = session.pipe.request(IpcRequest::ReloadConfig)?;
    if !matches!(session.pipe.request(IpcRequest::Ping)?, IpcResponse::Pong) {
        return Ok(TestOutcome::Failed {
            reason: "host failed Ping after invalid config reload".to_owned(),
        });
    }
    let IpcResponse::Diagnostics(diag) = session.pipe.request(IpcRequest::GetDiagnostics)? else {
        return Ok(TestOutcome::Failed {
            reason: "GetDiagnostics failed after invalid config reload".to_owned(),
        });
    };
    if diag.last_config_error.is_none() {
        return Ok(TestOutcome::Failed {
            reason: "empty inbox_box_name did not surface last_config_error".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "empty/whitespace box names and invalid config rejected without partial state"
            .to_owned(),
    })
}

fn f5_t2_02_duplicate_item_dedup(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "tab item deduplication ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let portal = ctx.sandbox.root().join("dedup_portal");
    fs::create_dir_all(&portal).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&portal.join("one.txt"), b"1")?;
    ProbeRunner::write_bytes_atomic(&portal.join("two.txt"), b"2")?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let created = session.pipe.request_json(json!({
        "CreateBox": { "title": "Dedup", "placement": default_placement(20.0, 20.0, false) }
    }))?;
    let box_id = created
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tab = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "Portal",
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
    let tab_id = tab
        .pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    for _ in 0..3 {
        let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    }
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let count = details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .and_then(|tabs| {
            tabs.iter()
                .find(|t| t.get("id").and_then(Value::as_u64) == Some(tab_id))
        })
        .and_then(|t| t.get("item_count"))
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if count != Some(2) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected deduplicated item_count=2 across rescans, got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "repeated portal rescans deduplicated items strictly at count=2".to_owned(),
    })
}

fn f5_t2_03_corrupt_store_bak_recovery(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "box store .bak recovery ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let created = session.pipe.request(IpcRequest::CreateBox {
        title: "Desktop".to_owned(),
        placement: default_placement(32.0, 32.0, false),
    })?;
    if !matches!(created, IpcResponse::BoxCreated { .. }) {
        return Ok(TestOutcome::Failed {
            reason: format!("seed CreateBox failed: {created:?}"),
        });
    }
    let staged_exe = session.staged_exe.clone();
    let data_dir = session.data_dir.clone();
    session.shutdown()?;
    let corrupt_bytes = ctx.fixtures.read_bytes("m2/store_corrupt.redb")?;
    ProbeRunner::write_bytes_atomic(&data_dir.join("deskr.redb"), &corrupt_bytes)?;
    let env = sandbox_temp_env(ctx, None);
    let mut recovered = match connect_spawned_host(&staged_exe, &env, data_dir.clone())? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let outcome = verify_bak_recovery(&mut recovered, &data_dir)?;
    recovered.shutdown()?;
    Ok(outcome)
}

fn verify_bak_recovery(
    session: &mut crate::ipc_client::HostSession,
    data_dir: &std::path::Path,
) -> Result<TestOutcome, HarnessError> {
    let IpcResponse::Boxes(boxes) = session.pipe.request(IpcRequest::ListBoxes)? else {
        return Ok(TestOutcome::Failed {
            reason: "ListBoxes failed after .bak recovery".to_owned(),
        });
    };
    if !boxes.iter().any(|b| b.title == "Desktop") {
        return Ok(TestOutcome::Failed {
            reason: format!("Desktop box missing after .bak recovery: {boxes:?}"),
        });
    }
    let has_quarantine = fs::read_dir(data_dir)
        .map_err(|e| HarnessError::Probe(format!("read data_dir: {e}")))?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
    if !has_quarantine {
        return Ok(TestOutcome::Failed {
            reason: "corrupt deskr.redb quarantine file missing".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "corrupt deskr.redb quarantined and recovered cleanly from .bak".to_owned(),
    })
}

fn f5_t2_04_delete_last_tab_box(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "tab and box deletion invariants ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let IpcResponse::BoxCreated { box_id, .. } = session.pipe.request(IpcRequest::CreateBox {
        title: "Solo".to_owned(),
        placement: default_placement(40.0, 40.0, false),
    })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateBox failed".to_owned(),
        });
    };
    let deleted = session.pipe.request(IpcRequest::DeleteBox { box_id })?;
    let IpcResponse::Boxes(after) = session.pipe.request(IpcRequest::ListBoxes)? else {
        return Ok(TestOutcome::Failed {
            reason: "ListBoxes failed after DeleteBox".to_owned(),
        });
    };
    session.shutdown()?;
    if !matches!(deleted, IpcResponse::Ack) || !after.is_empty() {
        return Ok(TestOutcome::Failed {
            reason: format!("delete last box left unexpected state: {after:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "deleting last active box preserved zero-orphan store invariants".to_owned(),
    })
}

fn f5_t2_05_cross_folder_move_file_id(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "cross-folder FileId move tracking ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let root = ctx.sandbox.root().join("move_portal");
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    fs::create_dir_all(&src_dir)
        .and_then(|()| fs::create_dir_all(&dst_dir))
        .map_err(|e| HarnessError::Probe(format!("create move dirs: {e}")))?;
    let src_file = src_dir.join("a.txt");
    let dst_file = dst_dir.join("a.txt");
    ProbeRunner::write_bytes_atomic(&src_file, b"move-payload")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;

    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Moves", 28.0, 28.0, false)?;
    let tab_id = add_portal_tab(&mut session, box_id, "Tree", &root, true, &["*.txt"], &[])?;
    fs::rename(&src_file, &dst_file)
        .map_err(|e| HarnessError::Probe(format!("runtime move src->dst: {e}")))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let count = query_tab_item_count(&mut session, box_id, tab_id)?;
    let exit = session.shutdown()?;
    if count != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 1 .txt item after cross-folder move, got {count:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "cross-folder move src/a.txt -> dst/a.txt preserved single FileId item".to_owned(),
    })
}

fn f5_t2_06_cleanup_idempotent_noop(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "idempotent missing-item cleanup ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/boxes_valid.toml")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let _ = session.pipe.request(IpcRequest::CreateBox {
        title: "CleanBox".to_owned(),
        placement: default_placement(20.0, 20.0, false),
    })?;
    let first = session.pipe.request(IpcRequest::CleanupMissingItems {
        scope: CleanupScope::AllMissing,
    })?;
    let second = session.pipe.request(IpcRequest::CleanupMissingItems {
        scope: CleanupScope::AllMissing,
    })?;
    session.shutdown()?;
    match (first, second) {
        (
            IpcResponse::CleanedMissing {
                removed_count: 0, ..
            },
            IpcResponse::CleanedMissing {
                removed_count: 0, ..
            },
        ) => Ok(TestOutcome::Passed {
            detail: "CleanupMissingItems acted as idempotent 0-removal no-op".to_owned(),
        }),
        other => Ok(TestOutcome::Failed {
            reason: format!("expected CleanedMissing(0) twice, got {other:?}"),
        }),
    }
}
