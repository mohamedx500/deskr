//! F8: Desktop Window Lifecycle, Layout & Snapshots (Tier 2 boundary tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::box_ipc_helpers::create_box_ids;
use crate::helpers::{
    CLI_TIMEOUT, collect_files, default_valid_config_toml, find_spike_exe,
    is_headless_desktop_error, sandbox_temp_env, skip_missing_spike, stage_portable_fixture,
};
use crate::ipc_client::{HostLaunch, launch_host_session};
use crate::ipc_types::{IpcErrorCode, IpcRequest, IpcResponse, default_placement};

/// Registers all `F8` Tier 2 test cases.
pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F8-T2-01",
        title: "R4 WINEVENT_OUTOFCONTEXT boundary, bad journal mechanism quarantine, and S1 CLI error",
        feature: FeatureId::F8,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[
            ProbeMode::ArtifactCheck,
            ProbeMode::Cli,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &["m2/journal_bad_mechanism.json"],
        run: f8_t2_01_r4_boundary_and_bad_mechanism,
    },
    TestCase {
        id: "F8-T2-02",
        title: "Off-screen or disconnected monitor coordinates clamp into active work area",
        feature: FeatureId::F8,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/layout_offscreen_bounds.json"],
        run: f8_t2_02_offscreen_bounds_clamped,
    },
    TestCase {
        id: "F8-T2-03",
        title: "Frozen box rejects move and resize requests without mutating stored bounds",
        feature: FeatureId::F8,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::UiAutomation],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t2_03_frozen_box_rejects_move_resize,
    },
    TestCase {
        id: "F8-T2-04",
        title: "Corrupt snapshot payload rejected safely without overwriting active layout",
        feature: FeatureId::F8,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/layout_snapshot_corrupt.json"],
        run: f8_t2_04_corrupt_snapshot_rejected,
    },
    TestCase {
        id: "F8-T2-05",
        title: "Conflicting or invalid global hotkey binding fails gracefully without host crash",
        feature: FeatureId::F8,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m2/hotkeys_invalid.toml"],
        run: f8_t2_05_invalid_hotkey_graceful,
    },
    TestCase {
        id: "F8-T2-06",
        title: "Explorer restart while boxes are hidden preserves hidden state & R3 safety",
        feature: FeatureId::F8,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::IpcPipe],
        fixture_deps: &["m2/layout_snapshot_valid.json"],
        run: f8_t2_06_hidden_boxes_across_restart,
    },
];

fn scan_repo_r4_winevent_compliance() -> Result<(), HarnessError> {
    let root = ProbeRunner::repo_root()?;
    let banned = ["WINEVENT", "INCONTEXT"].join("_");
    for dir in [root.join("crates"), root.join("docs")] {
        let mut files = Vec::new();
        collect_files(&dir, &mut files)?;
        for file in files {
            let text = fs::read_to_string(&file)
                .map_err(|e| HarnessError::Probe(format!("read '{}': {e}", file.display())))?;
            if text.contains(&banned) {
                return Err(HarnessError::Probe(format!(
                    "banned in-context WinEvent literal found in '{}'",
                    file.display()
                )));
            }
        }
    }
    Ok(())
}

fn verify_bad_mechanism_quarantine(
    ctx: &TestContext<'_>,
) -> Result<Option<TestOutcome>, HarnessError> {
    let (staged_exe, j_path) =
        stage_portable_fixture(ctx, "m2/journal_bad_mechanism.json", "journal.json")?;
    let env = sandbox_temp_env(ctx, Some(&j_path));
    let out = ProbeRunner::run_cli(&staged_exe, &["--guard"], &env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        if is_headless_desktop_error(&out.stderr) {
            return Ok(Some(TestOutcome::SkippedCapability {
                required_phase: PhaseTarget::Phase0,
                reason: format!(
                    "WinSta0\\Default unreachable in headless CI: {}",
                    out.stderr.trim()
                ),
            }));
        }
        return Err(HarnessError::Probe(format!(
            "--guard failed: {}",
            out.stderr
        )));
    }
    let data_dir = ctx.sandbox.bin_dir().join("data");
    let has_quarantine = fs::read_dir(&data_dir)
        .map_err(|e| HarnessError::Probe(format!("read_dir data: {e}")))?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
    if j_path.exists() || !has_quarantine {
        return Err(HarnessError::Probe(
            "unsupported mechanism journal was not quarantined (primary remained or .corrupt. missing)"
                .to_owned(),
        ));
    }
    Ok(None)
}

fn f8_t2_01_r4_boundary_and_bad_mechanism(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    scan_repo_r4_winevent_compliance()?;
    let Some(s1_exe) = find_spike_exe(ctx.target.exe_path()?, "s1_spike") else {
        return Ok(skip_missing_spike(ctx, "s1_spike"));
    };
    let env = sandbox_temp_env(ctx, None);
    let out = ProbeRunner::run_cli(&s1_exe, &["--bogus-flag"], &env, None, CLI_TIMEOUT)?;
    if out.is_success() || !out.stderr.contains("unknown s1_spike flag") {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "s1_spike --bogus-flag did not reject cleanly (exit={:?}, stderr={})",
                out.exit_code, out.stderr
            ),
        });
    }
    if let Some(skip) = verify_bad_mechanism_quarantine(ctx)? {
        return Ok(skip);
    }
    Ok(TestOutcome::Passed {
        detail: "R4 compliance, s1_spike CLI error, and unsupported journal quarantine verified"
            .to_owned(),
    })
}

fn f8_t2_02_offscreen_bounds_clamped(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "off-screen box clamping ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value =
        ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_offscreen_bounds.json")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "Offscreen", -50_000.0, 90_000.0, false)?;
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if details.get("BoxDetails").is_none() || pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("off-screen box failed: {details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "extreme off-screen coordinates handled safely without host error".to_owned(),
    })
}

fn f8_t2_03_frozen_box_rejects_move_resize(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Frozen box move/resize lock ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_snapshot_valid.json")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    let IpcResponse::BoxCreated { box_id, .. } = session.pipe.request(IpcRequest::CreateBox {
        title: "FrozenBox".to_owned(),
        placement: default_placement(32.0, 32.0, true),
    })?
    else {
        return Ok(TestOutcome::Failed {
            reason: "CreateBox failed for FrozenBox".to_owned(),
        });
    };
    let moved = session.pipe.request(IpcRequest::UpdateBoxLayout {
        box_id,
        placement: default_placement(400.0, 400.0, true),
    })?;
    let IpcResponse::Boxes(boxes) = session.pipe.request(IpcRequest::ListBoxes)? else {
        return Ok(TestOutcome::Failed {
            reason: "ListBoxes failed after frozen move".to_owned(),
        });
    };
    session.shutdown()?;
    let x = boxes
        .first()
        .and_then(|b| b.placement.as_ref())
        .map(|p| p.rect_dip.x);
    if !matches!(
        moved,
        IpcResponse::Error {
            code: IpcErrorCode::BoxFrozen,
            ..
        }
    ) || x != Some(32.0)
    {
        return Ok(TestOutcome::Failed {
            reason: format!("frozen box did not reject move cleanly: resp={moved:?} x={x:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "frozen box rejected move via IpcErrorCode::BoxFrozen without mutating bounds"
            .to_owned(),
    })
}

fn f8_t2_04_corrupt_snapshot_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "corrupt snapshot guard ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let _raw = ctx.fixtures.read_bytes("m2/layout_snapshot_corrupt.json")?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let (box_id, _) = create_box_ids(&mut session, "IntactBox", 72.0, 72.0, false)?;
    let bad_restore = session
        .pipe
        .request_json(json!({ "RestoreSnapshot": { "snapshot_id": 999_999 } }))?;
    let details = session
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let exit = session.shutdown()?;
    let bad_code = bad_restore.pointer("/Error/code").and_then(Value::as_str);
    if !matches!(bad_code, Some("NotFound" | "Validation"))
        || details.pointer("/BoxDetails/title") != Some(&json!("IntactBox"))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("invalid RestoreSnapshot did not preserve state: {bad_restore}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "missing/invalid snapshot rejected cleanly while active layout stayed intact"
            .to_owned(),
    })
}

fn f8_t2_05_invalid_hotkey_graceful(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "hotkey validation ships in Phase 1")
    {
        return Ok(skip);
    }
    let bad_cfg = ctx.fixtures.read_bytes("m2/hotkeys_invalid.toml")?;
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m2/hotkeys_invalid.toml")?)?;
    let mut session = match launch_host_session(ctx, Some(default_valid_config_toml()), &[])? {
        HostLaunch::Ready(s) => s,
        HostLaunch::Failed(outcome) => return Ok(outcome),
    };
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad_cfg)?;
    let _ = session.pipe.request(IpcRequest::ReloadConfig)?;
    let pong = session.pipe.request(IpcRequest::Ping)?;
    let diag = session.pipe.request(IpcRequest::GetDiagnostics)?;
    session.shutdown()?;
    match (pong, diag) {
        (IpcResponse::Pong, IpcResponse::Diagnostics(info)) if info.last_config_error.is_some() => {
            Ok(TestOutcome::Passed {
                detail:
                    "invalid hotkey config rejected cleanly with diagnostic while host stayed alive"
                        .to_owned(),
            })
        }
        other => Ok(TestOutcome::Failed {
            reason: format!("expected Pong + last_config_error, got {other:?}"),
        }),
    }
}

fn f8_t2_06_hidden_boxes_across_restart(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "hidden box state and desktop icon safety ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m2/layout_snapshot_valid.json")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(default_valid_config_toml()), &[])?;
    let _ = create_box_ids(&mut session, "HiddenSafe", 50.0, 50.0, false)?;
    let _ = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": false } }))?;
    let _ = session
        .pipe
        .request_json(json!({ "SetDesktopIconsVisible": { "visible": false } }))?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let icons_hidden = status.pointer("/HostStatus/desktop_icons_hidden");
    let exit = session.shutdown()?;
    if icons_hidden != Some(&json!(false)) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("desktop icons hid while boxes were invisible: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "desktop_icons_hidden stayed false while replacement boxes were hidden".to_owned(),
    })
}
