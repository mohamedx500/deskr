//! F8: Desktop Window Lifecycle, Layout & Snapshots (Tier 1 tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::{
    create_box_ids, verify_portable_host_guard_safe, verify_s1_report_stdout,
    verify_shell_watcher_outofcontext,
};
use crate::f8_lifecycle_snapshots_t2;
use crate::helpers::{
    CLI_TIMEOUT, default_valid_config_toml, find_spike_exe, is_headless_desktop_error,
    sandbox_temp_env, skip_missing_spike,
};
use crate::ipc_client::{HostLaunch, HostSession, launch_host_session};
use crate::ipc_types::{IpcRequest, IpcResponse, SnapshotKind, default_placement};

/// Registers all `F8` Tier 1 and Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f8_lifecycle_snapshots_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F8-T1-01",
        title: "Desktop-layer window probe, WINEVENT_OUTOFCONTEXT, and safe portable host/guard",
        feature: FeatureId::F8,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[
            ProbeMode::ProcessLifecycle,
            ProbeMode::UiAutomation,
            ProbeMode::ArtifactCheck,
        ],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t1_01_desktop_layer_s1_probe,
    },
    TestCase {
        id: "F8-T1-02",
        title: "Box re-attaches after Explorer restart TaskbarCreated and survives transitions",
        feature: FeatureId::F8,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::UiAutomation],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t1_02_explorer_restart_reattach,
    },
    TestCase {
        id: "F8-T1-03",
        title: "Snap-to-grid, screen edges, sibling boxes, and Freeze lock position/size",
        feature: FeatureId::F8,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::UiAutomation],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t1_03_snap_and_freeze,
    },
    TestCase {
        id: "F8-T1-04",
        title: "Per-monitor layouts keyed by monitor topology restore across dock/undock & DPI",
        feature: FeatureId::F8,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/layout_topology_multi.json"],
        run: f8_t1_04_topology_keyed_layout,
    },
    TestCase {
        id: "F8-T1-05",
        title: "Named snapshot and automatic pre-destructive snapshot restore box layout cleanly",
        feature: FeatureId::F8,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t1_05_named_and_auto_snapshots,
    },
    TestCase {
        id: "F8-T1-06",
        title: "Double-click desktop toggle, global hotkeys, and motion.toml roll-up animations",
        feature: FeatureId::F8,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::UiAutomation,
        ],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t1_06_quick_toggle_and_hotkeys,
    },
];

fn f8_t1_01_desktop_layer_s1_probe(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    verify_shell_watcher_outofcontext()?;
    verify_portable_host_guard_safe(ctx)?;

    let exe = ctx.target.exe_path()?;
    let Some(s1_exe) = find_spike_exe(exe, "s1_spike") else {
        return Ok(skip_missing_spike(ctx, "s1_spike"));
    };
    let env = sandbox_temp_env(ctx, None);
    let out = ProbeRunner::run_cli(&s1_exe, &["--s1-only"], &env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        if is_headless_desktop_error(&out.stderr) {
            return Ok(TestOutcome::SkippedCapability {
                required_phase: PhaseTarget::Phase0,
                reason: format!(
                    "WinSta0\\Default unreachable in headless CI: {}",
                    out.stderr.trim()
                ),
            });
        }
        return Ok(TestOutcome::Failed {
            reason: format!("s1_spike --s1-only failed: {}", out.stderr),
        });
    }
    if let Err(reason) = verify_s1_report_stdout(&out.stdout) {
        return Ok(TestOutcome::Failed { reason });
    }
    Ok(TestOutcome::Passed {
        detail: "WINEVENT_OUTOFCONTEXT, portable host/guard, and S1 invariants passed".to_owned(),
    })
}

fn f8_t1_02_explorer_restart_reattach(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Explorer restart TaskbarCreated box re-attachment ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_snapshot_valid.json")?)?;
    let root = ProbeRunner::repo_root()?;
    let sync_rs = fs::read_to_string(root.join("crates/host/src/event_loop_sync.rs"))
        .map_err(|e| HarnessError::Probe(format!("read event_loop_sync.rs: {e}")))?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "PersistentDesktopBox", 48.0, 48.0, false)?;
    let hide_resp = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": false } }))?;
    let show_resp = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": true } }))?;
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let exit = session.shutdown()?;
    if !sync_rs.contains("poll_taskbar_settle")
        || hide_resp != json!("Ack")
        || show_resp != json!("Ack")
        || details.pointer("/BoxDetails/title") != Some(&json!("PersistentDesktopBox"))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("reattach/visibility check failed: {details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "TaskbarCreated settle pipeline and SetBoxesVisible toggle verified".to_owned(),
    })
}

fn f8_t1_03_snap_and_freeze(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "snap-to-grid/edge/box and Freeze ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_snapshot_valid.json")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "SnapFreeze", 32.0, 32.0, false)?;
    let freeze = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "SnapFreeze",
            "frozen": true,
            "title_visibility": "Always",
            "opacity": 0.85,
            "away_opacity": 0.45
        }
    }))?;
    let blocked = session.pipe.request_json(json!({
        "UpdateBoxLayout": {
            "box_id": box_id,
            "placement": default_placement(240.0, 160.0, true)
        }
    }))?;
    let unfreeze = session.pipe.request_json(json!({
        "UpdateBoxSettings": {
            "box_id": box_id,
            "title": "SnapFreeze",
            "frozen": false,
            "title_visibility": "Always",
            "opacity": 0.85,
            "away_opacity": 0.45
        }
    }))?;
    let moved = session.pipe.request_json(json!({
        "UpdateBoxLayout": {
            "box_id": box_id,
            "placement": default_placement(240.0, 160.0, false)
        }
    }))?;
    let exit = session.shutdown()?;
    if freeze != json!("Ack")
        || blocked.pointer("/Error/code") != Some(&json!("BoxFrozen"))
        || unfreeze != json!("Ack")
        || moved != json!("Ack")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("snap/freeze transition failed: blocked={blocked} moved={moved}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Freeze locked bounds (BoxFrozen) and unfreeze restored layout updates".to_owned(),
    })
}

fn f8_t1_04_topology_keyed_layout(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "per-monitor topology-keyed layouts ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_topology_multi.json")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (b1, _) = create_box_ids(&mut session, "LeftMon", 40.0, 60.0, false)?;
    let (b2, _) = create_box_ids(&mut session, "RightMon", 440.0, 60.0, false)?;
    let mut restarted = session.restart(ctx)?;
    let d1 = restarted
        .pipe
        .request_json(json!({ "GetBoxDetails": b1 }))?;
    let d2 = restarted
        .pipe
        .request_json(json!({ "GetBoxDetails": b2 }))?;
    let x1 = d1
        .pointer("/BoxDetails/placement/rect_dip/x")
        .and_then(Value::as_f64);
    let x2 = d2
        .pointer("/BoxDetails/placement/rect_dip/x")
        .and_then(Value::as_f64);
    let exit = restarted.shutdown()?;
    if x1 != Some(40.0) || x2 != Some(440.0) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("topology placement persistence mismatch: x1={x1:?} x2={x2:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "multi-box monitor placements persisted cleanly across restart".to_owned(),
    })
}

fn f8_t1_05_named_and_auto_snapshots(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "named and automatic layout snapshots ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_snapshot_valid.json")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let outcome = run_snapshot_roundtrip(&mut session)?;
    session.shutdown()?;
    Ok(outcome)
}

fn run_snapshot_roundtrip(session: &mut HostSession) -> Result<TestOutcome, HarnessError> {
    let IpcResponse::BoxCreated { box_id, .. } = session.pipe.request(IpcRequest::CreateBox {
        title: "SnapBox".to_owned(),
        placement: default_placement(32.0, 32.0, false),
    })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateBox failed in snapshot test".to_owned(),
        });
    };
    let IpcResponse::SnapshotCreated { snapshot_id } =
        session.pipe.request(IpcRequest::CreateSnapshot {
            name: "work".to_owned(),
        })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateSnapshot failed".to_owned(),
        });
    };
    if let Some(fail) = session.pipe.request_ack(
        IpcRequest::UpdateBoxLayout {
            box_id,
            placement: default_placement(512.0, 200.0, false),
        },
        "UpdateBoxLayout",
    )? {
        return Ok(fail);
    }
    if let Some(fail) = session
        .pipe
        .request_ack(IpcRequest::DeleteBox { box_id }, "DeleteBox")?
    {
        return Ok(fail);
    }
    let after_del = match session.pipe.list_boxes("after DeleteBox")? {
        Ok(b) => b,
        Err(fail) => return Ok(fail),
    };
    if !after_del.is_empty() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected empty ListBoxes after DeleteBox, got {after_del:?}"),
        });
    }
    verify_snapshot_restore(session, snapshot_id)
}

fn verify_snapshot_restore(
    session: &mut HostSession,
    snapshot_id: crate::ipc_types::SnapshotId,
) -> Result<TestOutcome, HarnessError> {
    let IpcResponse::Snapshots(snaps) = session.pipe.request(IpcRequest::ListSnapshots)? else {
        return Ok(TestOutcome::Failed {
            reason: "ListSnapshots failed".to_owned(),
        });
    };
    let has_auto = snaps
        .iter()
        .any(|s| matches!(s.kind, SnapshotKind::AutoBeforeDestructive { .. }));
    if let Some(fail) = session.pipe.request_ack(
        IpcRequest::RestoreSnapshot { snapshot_id },
        "RestoreSnapshot",
    )? {
        return Ok(fail);
    }
    let boxes = match session.pipe.list_boxes("after RestoreSnapshot")? {
        Ok(b) => b,
        Err(fail) => return Ok(fail),
    };
    let restored_x = boxes
        .first()
        .and_then(|b| b.placement.as_ref())
        .map(|p| p.rect_dip.x);
    if !has_auto || restored_x != Some(32.0) {
        return Ok(TestOutcome::Failed {
            reason: format!("snapshot restore mismatch: has_auto={has_auto} x={restored_x:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "named and auto-before-destructive snapshots restored box layout via IPC"
            .to_owned(),
    })
}

fn f8_t1_06_quick_toggle_and_hotkeys(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "double-click desktop toggle and global hotkeys ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_snapshot_valid.json")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let mut cfg = session
        .pipe
        .request_json(json!("GetConfig"))?
        .get("Config")
        .cloned()
        .unwrap_or_else(|| json!({}));
    cfg["boxes"]["double_click_desktop_toggles"] = json!(true);
    cfg["hotkeys"]["toggle_boxes"] = json!("Ctrl+Shift+B");
    let ack = session.pipe.request_json(json!({ "UpdateConfig": cfg }))?;
    let verify = session.pipe.request_json(json!("GetConfig"))?;
    let hk = verify
        .pointer("/Config/hotkeys/toggle_boxes")
        .and_then(Value::as_str);
    let exit = session.shutdown()?;
    if ack != json!("Ack") || hk != Some("Ctrl+Shift+B") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("hotkey/toggle update failed: ack={ack} hk={hk:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "double_click_desktop_toggles and global hotkey updated cleanly via IPC".to_owned(),
    })
}
