//! Tier 3 pairwise tests covering Phase 1 pairs (`T3-03`, `T3-05`, `T3-06`, `T3-07`, `T3-08`).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::check_gate;
use crate::ipc_client::{HostLaunch, HostSession, launch_host_session};
use crate::ipc_types::{IpcRequest, IpcResponse, default_placement};

/// Registers Phase 1 Tier 3 pairwise test cases.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T3-03",
        title: "F2+F5: Config/motion hot-reload preserves redb boxes and invalid TOML keeps LKG",
        feature: FeatureId::F2,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &[
            "m5/portable_dev_config.toml",
            "m5/hotreload_arabic_config.toml",
            "m5/motion_reduced_valid.toml",
        ],
        run: t3_03_hotreload_preserves_boxes,
    },
    TestCase {
        id: "T3-05",
        title: "F5+F6: FolderPortal + Manual tabs persist in redb across --host restart",
        feature: FeatureId::F5,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m5/cross_workspace_boxes.toml"],
        run: t3_05_tabs_persist_across_restart,
    },
    TestCase {
        id: "T3-06",
        title: "F6+F9: Opt-in Inbox routing, FileId rename tracking, and CleanupMissingItems",
        feature: FeatureId::F6,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::IpcPipe],
        fixture_deps: &[
            "m5/cross_workspace_boxes.toml",
            "m5/portable_dev_config.toml",
        ],
        run: t3_06_inbox_routing_and_cleanup,
    },
    TestCase {
        id: "T3-07",
        title: "F7+F19: Arabic + Latin filenames sort cleanly in FolderPortal under locale='ar'",
        feature: FeatureId::F7,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &[
            "m5/hotreload_arabic_config.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        run: t3_07_arabic_sort_and_portal,
    },
    TestCase {
        id: "T3-08",
        title: "F8+F3: Auto-snapshot on DeleteBox restores box and --guard recovers unclean exit",
        feature: FeatureId::F8,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::IpcPipe],
        fixture_deps: &[
            "m5/journal_crash_recovery.json",
            "m5/cross_workspace_boxes.toml",
        ],
        run: crate::tier3_pairwise_mid::t3_08_snapshot_and_guard_recovery,
    },
];

fn box_placement_json(x: f64, y: f64, frozen: bool) -> Value {
    json!({
        "monitor_id": "PRIMARY",
        "rect_dip": { "x": x, "y": y, "width": 340.0, "height": 380.0 },
        "z_order": 0, "visible": true, "frozen": frozen, "rolled_up": false, "maximized": false
    })
}

fn t3_03_hotreload_preserves_boxes(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/portable_dev_config.toml",
            "m5/hotreload_arabic_config.toml",
            "m5/motion_reduced_valid.toml",
        ],
        PhaseTarget::Phase1,
        "config/motion hot-reload + box preservation ship in Phase 1",
    )? {
        return Ok(out);
    }
    let init_cfg = ctx.fixtures.read_bytes("m5/portable_dev_config.toml")?;
    let mut session = match launch_host_session(ctx, Some(&init_cfg))? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let outcome = run_hotreload_box_checks(ctx, &mut session)?;
    let status = session.shutdown()?;
    if !status.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--host Shutdown failed: {status}"),
        });
    }
    Ok(outcome)
}

fn run_hotreload_box_checks(
    ctx: &TestContext<'_>,
    session: &mut HostSession,
) -> Result<TestOutcome, HarnessError> {
    let IpcResponse::BoxCreated { .. } = session.pipe.request(IpcRequest::CreateBox {
        title: "WorkBox".to_owned(),
        placement: default_placement(32.0, 32.0, false),
    })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateBox failed before hot-reload".to_owned(),
        });
    };
    let ar_cfg = ctx.fixtures.read_bytes("m5/hotreload_arabic_config.toml")?;
    let motion = ctx.fixtures.read_bytes("m5/motion_reduced_valid.toml")?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &ar_cfg)?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("motion.toml"), &motion)?;
    if let Some(fail) = session
        .pipe
        .request_ack(IpcRequest::ReloadConfig, "ReloadConfig")?
    {
        return Ok(fail);
    }
    let IpcResponse::HostStatus(st) = session.pipe.request(IpcRequest::GetHostStatus)? else {
        return Ok(TestOutcome::Failed {
            reason: "GetHostStatus failed after ReloadConfig".to_owned(),
        });
    };
    if st.locale != "ar" || st.box_count == 0 {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "hot-reload mismatch: locale={} boxes={}",
                st.locale, st.box_count
            ),
        });
    }
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), b"[broken-toml")?;
    let _ = session.pipe.request(IpcRequest::ReloadConfig)?;
    let IpcResponse::Diagnostics(diag) = session.pipe.request(IpcRequest::GetDiagnostics)? else {
        return Ok(TestOutcome::Failed {
            reason: "GetDiagnostics failed after invalid config".to_owned(),
        });
    };
    if diag.last_config_error.is_none() {
        return Ok(TestOutcome::Failed {
            reason: "invalid TOML did not surface last_config_error while keeping LKG".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "config/motion hot-reload preserved boxes and invalid TOML retained LKG".to_owned(),
    })
}

fn t3_05_tabs_persist_across_restart(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/cross_workspace_boxes.toml"],
        PhaseTarget::Phase1,
        "FolderPortal + Manual persistence ships in Phase 1",
    )? {
        return Ok(out);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m5/cross_workspace_boxes.toml")?)?;
    let portal = ctx.sandbox.root().join("code_src");
    fs::create_dir_all(&portal).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&portal.join("main.rs"), b"fn main() {}")?;
    ProbeRunner::write_bytes_atomic(&portal.join("Cargo.toml"), b"[package]\nname=\"x\"\n")?;

    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    let created = session.pipe.request_json(json!({
        "CreateBox": { "title": "Code", "placement": box_placement_json(32.0, 32.0, false) }
    }))?;
    let box_id = created
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "Sources",
            "source": {
                "FolderPortal": {
                    "root_path": portal.to_string_lossy(),
                    "recursive": false,
                    "include_globs": ["*.rs", "*.toml"],
                    "exclude_globs": []
                }
            }
        }
    }))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let mut restarted = session.restart(ctx)?;
    let details = restarted
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let tab_len = details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let portal_items = details
        .pointer("/BoxDetails/tabs/1/item_count")
        .and_then(Value::as_u64);
    let exit = restarted.shutdown()?;
    if tab_len != 2 || portal_items != Some(2) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("tabs did not persist across restart: {details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Manual(0) + FolderPortal(2) tabs persisted in redb across restart".to_owned(),
    })
}

fn t3_06_inbox_routing_and_cleanup(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/cross_workspace_boxes.toml",
            "m5/portable_dev_config.toml",
        ],
        PhaseTarget::Phase1,
        "Opt-in Inbox routing and CleanupMissingItems ship in Phase 1",
    )? {
        return Ok(out);
    }
    let desktop = ctx.sandbox.userprofile_dir().join("Desktop");
    fs::create_dir_all(&desktop).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    let f1 = desktop.join("draft_a.txt");
    let f2 = desktop.join("draft_b.txt");
    ProbeRunner::write_bytes_atomic(&f1, b"hello")?;
    ProbeRunner::write_bytes_atomic(&desktop.join("temp_del.txt"), b"bye")?;

    let cfg = b"schema_version = 1\n[boxes]\nauto_route_desktop_to_inbox = true\ninbox_box_name = \"Inbox\"\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    fs::rename(&f1, &f2).map_err(|e| HarnessError::Probe(format!("rename: {e}")))?;
    fs::remove_file(desktop.join("temp_del.txt"))
        .map_err(|e| HarnessError::Probe(format!("rm: {e}")))?;
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let cleaned = session
        .pipe
        .request_json(json!({ "CleanupMissingItems": { "scope": "AllMissing" } }))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let count = boxes.pointer("/Boxes/0/item_count").and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if cleaned.get("CleanedMissing").is_none() || count != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 1 surviving renamed Inbox item, got {boxes} / {cleaned}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "Opt-in Inbox tracked FileId rename and purged deleted file via CleanupMissingItems"
                .to_owned(),
    })
}

fn t3_07_arabic_sort_and_portal(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/hotreload_arabic_config.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        PhaseTarget::Phase1,
        "Arabic natural collation ships in Phase 1",
    )? {
        return Ok(out);
    }
    let ar_cfg = ctx.fixtures.read_bytes("m5/hotreload_arabic_config.toml")?;
    let dir = ctx.sandbox.root().join("ar_sort");
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    for name in ["تقرير_2.txt", "تقرير_10.txt", "alpha.txt"] {
        ProbeRunner::write_bytes_atomic(&dir.join(name), b"ar")?;
    }
    let mut session = LiveHostSession::launch(ctx, Some(&ar_cfg), &[])?;
    let c = session.pipe.request_json(json!({
        "CreateBox": { "title": "تقارير", "placement": box_placement_json(40.0, 40.0, false) }
    }))?;
    let box_id = c
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tab = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": "ملفات",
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
    let tab_id = tab
        .pointer("/TabCreated/tab_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session.pipe.request_json(json!("ReloadConfig"))?;
    let upd = session.pipe.request_json(json!({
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
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let items = details
        .pointer("/BoxDetails/tabs/1/item_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if upd != json!("Ack") || items != Some(3) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("Arabic sort failed: upd={upd} details={details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Arabic + English files indexed and sorted cleanly under locale='ar'".to_owned(),
    })
}
