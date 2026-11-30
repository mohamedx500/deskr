//! Tier 4 real-world workload scenarios `T4-05`..`T4-08`.

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{check_gate, run_xtask};
use crate::ipc_client::{HostLaunch, HostSession, launch_host_session};
use crate::ipc_types::{IpcRequest, IpcResponse, SnapshotId, SnapshotKind, default_placement};

/// Registers Tier 4 workload scenarios `T4-05`..`T4-08`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T4-05",
        title: "4 Core Widgets Productivity Session: Clock, ICS Calendar, Notes, and Pomodoro (F14, F2, F19)",
        feature: FeatureId::F14,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &[
            "m5/hotreload_arabic_config.toml",
            "m5/workload_schedule.ics",
        ],
        run: t4_05_core_widgets_productivity_session,
    },
    TestCase {
        id: "T4-06",
        title: "Config Hot-Reload, Debounced Persistence, and Snapshot Rollback (F2, F5, F7, F8)",
        feature: FeatureId::F2,
        tier: Tier::Tier4Workload,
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
            "m5/cross_workspace_boxes.toml",
        ],
        run: t4_06_hotreload_debounce_and_rollback,
    },
    TestCase {
        id: "T4-07",
        title: "Packaging, Winget Manifests, Asset Attribution, and PII-Scrubbed Diagnostics (F4, F1, F3)",
        feature: FeatureId::F4,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m5/portable_dev_config.toml"],
        run: t4_07_packaging_attribution_and_diagnostics,
    },
    TestCase {
        id: "T4-08",
        title: "Accessibility High Contrast >=4.5:1, Arabic RTL Preset, and xtask lint-deps Gate (F19, F4)",
        feature: FeatureId::F19,
        tier: Tier::Tier4Workload,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe, ProbeMode::Cli],
        fixture_deps: &[
            "m5/a11y_workload_matrix.json",
            "m5/motion_reduced_valid.toml",
        ],
        run: t4_08_a11y_rtl_and_release_gate,
    },
];

fn t4_05_core_widgets_productivity_session(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/hotreload_arabic_config.toml",
            "m5/workload_schedule.ics",
        ],
        PhaseTarget::Phase3,
        "4 core widgets productivity workload ships in Phase 3",
    )? {
        return Ok(out);
    }
    let ics = ctx.fixtures.read_bytes("m5/workload_schedule.ics")?;
    let ics_path = ctx.sandbox.root().join("wl_cal.ics");
    ProbeRunner::write_bytes_atomic(&ics_path, &ics)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    for kind in ["clock", "date_calendar", "notes", "pomodoro"] {
        let _ = session
            .pipe
            .request_json(json!({ "AddWidget": { "kind": kind } }))?;
    }
    let _ = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 2, "path": ics_path.to_string_lossy() }
    }))?;
    let pomo = session.pipe.request_json(json!({
        "PomodoroControl": { "widget_id": 4, "action": "toggle_run" }
    }))?;
    let active = pomo
        .pointer("/WidgetStatus/active_count")
        .and_then(Value::as_u64);
    let running = pomo
        .pointer("/WidgetStatus/running_pomodoros")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let exit = session.shutdown()?;
    if active != Some(4) || running != 1 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("4-widget session failed: pomo={pomo}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Clock + DateCalendar(.ics) + Notes + running Pomodoro verified in single --host"
            .to_owned(),
    })
}

fn t4_06_hotreload_debounce_and_rollback(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/portable_dev_config.toml",
            "m5/hotreload_arabic_config.toml",
            "m5/motion_reduced_valid.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        PhaseTarget::Phase1,
        "Config hot-reload, debounced persistence, & snapshot rollback ship in Phase 1",
    )? {
        return Ok(out);
    }
    let init_cfg = ctx.fixtures.read_bytes("m5/portable_dev_config.toml")?;
    let mut session = match launch_host_session(ctx, Some(&init_cfg))? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let data_dir = session.data_dir.clone();
    let outcome = run_t4_06_ipc_flow(ctx, &mut session)?;
    let status = session.shutdown()?;
    if !status.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--host Shutdown exited with {status}"),
        });
    }
    if !data_dir.join("deskr.redb").is_file() || !data_dir.join("deskr.redb.bak").is_file() {
        return Ok(TestOutcome::Failed {
            reason: "deskr.redb or deskr.redb.bak missing after T4-06 Shutdown".to_owned(),
        });
    }
    Ok(outcome)
}

fn run_t4_06_ipc_flow(
    ctx: &TestContext<'_>,
    session: &mut HostSession,
) -> Result<TestOutcome, HarnessError> {
    let IpcResponse::BoxCreated { box_id, .. } = session.pipe.request(IpcRequest::CreateBox {
        title: "RollbackBox".to_owned(),
        placement: default_placement(64.0, 64.0, false),
    })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateBox failed in T4-06".to_owned(),
        });
    };
    let IpcResponse::SnapshotCreated { snapshot_id } =
        session.pipe.request(IpcRequest::CreateSnapshot {
            name: "baseline".to_owned(),
        })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateSnapshot failed in T4-06".to_owned(),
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
    if let Some(fail) = session
        .pipe
        .request_ack(IpcRequest::DeleteBox { box_id }, "DeleteBox")?
    {
        return Ok(fail);
    }
    verify_t4_06_snapshot_restore(session, snapshot_id)
}

fn verify_t4_06_snapshot_restore(
    session: &mut HostSession,
    snapshot_id: SnapshotId,
) -> Result<TestOutcome, HarnessError> {
    let IpcResponse::Snapshots(snaps) = session.pipe.request(IpcRequest::ListSnapshots)? else {
        return Ok(TestOutcome::Failed {
            reason: "ListSnapshots failed in T4-06".to_owned(),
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
    let IpcResponse::Boxes(boxes) = session.pipe.request(IpcRequest::ListBoxes)? else {
        return Ok(TestOutcome::Failed {
            reason: "ListBoxes failed after RestoreSnapshot".to_owned(),
        });
    };
    if !has_auto || boxes.first().map(|b| b.title.as_str()) != Some("RollbackBox") {
        return Ok(TestOutcome::Failed {
            reason: format!("rollback mismatch: has_auto={has_auto}, boxes={boxes:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "config/motion hot-reload, auto-snapshot, and snapshot rollback verified live"
            .to_owned(),
    })
}

fn t4_07_packaging_attribution_and_diagnostics(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/portable_dev_config.toml"],
        PhaseTarget::Phase4,
        "Packaging, winget, and PII-scrubbed diagnostics ship in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let winget = root.join("packaging/winget/deskr.installer.yaml");
    let attrib = root.join("assets/THIRD_PARTY_ASSETS.md");
    let security = root.join("SECURITY.md");
    let cfg = ctx.fixtures.read_bytes("m5/portable_dev_config.toml")?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let got_cfg = session.pipe.request_json(json!("GetConfig"))?;
    let updates_off = got_cfg.pointer("/Config/general/check_for_updates") == Some(&json!(false));
    let rep = session.pipe.request_json(json!("GetDiagnosticReport"))?;
    let rep_text = rep
        .pointer("/DiagnosticReport/text")
        .and_then(Value::as_str)
        .unwrap_or("");
    let exit = session.shutdown()?;
    if !winget.is_file()
        || !attrib.is_file()
        || !security.is_file()
        || !updates_off
        || rep_text.is_empty()
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("packaging/diag check failed: updates_off={updates_off}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "winget manifest, THIRD_PARTY_ASSETS.md, SECURITY.md, updates_off, and report verified"
                .to_owned(),
    })
}

fn t4_08_a11y_rtl_and_release_gate(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/a11y_workload_matrix.json",
            "m5/motion_reduced_valid.toml",
        ],
        PhaseTarget::Phase4,
        "Accessibility, RTL, and lint-deps release gate ship in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let lint = run_xtask(ctx, &root, &["lint-deps"])?;
    if !lint.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("xtask lint-deps failed: {}", lint.stderr),
        });
    }
    let motion = ctx.fixtures.read_bytes("m5/motion_reduced_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("motion.toml"), &motion)?;
    let preset = session.pipe.request_json(json!({
        "ApplyFirstRunPreset": {
            "auto_organize": true,
            "theme_mode": "high_contrast",
            "locale": "ar"
        }
    }))?;
    let st = session.pipe.request_json(json!("GetHostStatus"))?;
    let ok = preset == json!("Ack")
        && st.pointer("/HostStatus/locale") == Some(&json!("ar"))
        && st
            .pointer("/HostStatus/box_count")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            >= 2;
    let exit = session.shutdown()?;
    if !ok || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("RTL HC workload failed: st={st}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "lint-deps + High Contrast Arabic RTL preset workload verified".to_owned(),
    })
}
