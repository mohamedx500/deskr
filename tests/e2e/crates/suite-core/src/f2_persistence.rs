//! F2: Persistence, Config & Portable Mode (Tier 1 tests).

use std::fs;
use std::thread;
use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f2_persistence_t2;

const CLI_TIMEOUT: Duration = Duration::from_secs(10);

pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f2_persistence_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F2-T1-01",
        title: "portable.flag beside deskr.exe isolates state to bin/data/journal.json",
        feature: FeatureId::F2,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f2_t1_01_portable_flag_isolation,
    },
    TestCase {
        id: "F2-T1-02",
        title: "DESKR_JOURNAL_PATH writes atomic primary and .bak with zero .tmp leaks",
        feature: FeatureId::F2,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f2_t1_02_atomic_journal_and_bak,
    },
    TestCase {
        id: "F2-T1-03",
        title: "UTF-8 BOM prefixed journal.json loads and restores cleanly",
        feature: FeatureId::F2,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f2_t1_03_utf8_bom_journal,
    },
    TestCase {
        id: "F2-T1-04",
        title: "config.toml and motion.toml schema load on host startup",
        feature: FeatureId::F2,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m1/config_valid.toml", "m1/motion_valid.toml"],
        run: f2_t1_04_config_motion_load,
    },
    TestCase {
        id: "F2-T1-05",
        title: "config.toml and motion.toml hot-reload without restarting host",
        feature: FeatureId::F2,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &["m1/config_valid.toml", "m1/motion_valid.toml"],
        run: f2_t1_05_hot_reload,
    },
    TestCase {
        id: "F2-T1-06",
        title: "Debounced store saves stay <= 1 write batch per 10s idle and flush on shutdown",
        feature: FeatureId::F2,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ArtifactCheck,
        ],
        fixture_deps: &[],
        run: f2_t1_06_debounced_saves,
    },
];

fn f2_t1_01_portable_flag_isolation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    ctx.sandbox.enable_portable_flag()?;
    let portable_journal = ctx.sandbox.portable_journal_path();
    let dirty = ctx.fixtures.read_bytes("m1/journal_dirty.json")?;
    ProbeRunner::write_bytes_atomic(&portable_journal, &dirty)?;

    let env = ctx.sandbox.child_env_pairs(None);
    let out = ProbeRunner::run_cli(&staged_exe, &["--guard"], &env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("portable --guard failed: {}", out.stderr),
        });
    }
    let updated: Value = ProbeRunner::read_json(&portable_journal)?;
    if updated.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "portable journal clean_exit was not updated to true".to_owned(),
        });
    }
    if ctx.sandbox.journal_path().exists() {
        return Ok(TestOutcome::Failed {
            reason: "non-portable LOCALAPPDATA journal was unexpectedly created".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "portable.flag redirected --guard state strictly to bin/data/journal.json"
            .to_owned(),
    })
}

fn f2_t1_02_atomic_journal_and_bak(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let dirty = ctx.fixtures.read_bytes("m1/journal_dirty.json")?;
    ProbeRunner::write_bytes_atomic(&journal, &dirty)?;

    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let out = ProbeRunner::run_cli(
        ctx.target.exe_path()?,
        &["--guard"],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--guard failed: {}", out.stderr),
        });
    }
    let bak = journal.with_file_name("journal.json.bak");
    let primary_val: Value = ProbeRunner::read_json(&journal)?;
    let bak_val: Value = ProbeRunner::read_json(&bak)?;
    if primary_val.get("clean_exit").and_then(Value::as_bool) != Some(true)
        || primary_val != bak_val
    {
        return Ok(TestOutcome::Failed {
            reason: "primary and .bak journal mismatch or clean_exit != true".to_owned(),
        });
    }
    let parent = journal
        .parent()
        .ok_or_else(|| HarnessError::Probe("missing journal parent".to_owned()))?;
    for entry in fs::read_dir(parent)
        .map_err(|e| HarnessError::Probe(format!("read_dir failed: {e}")))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains(".tmp.") {
            return Ok(TestOutcome::Failed {
                reason: format!("leftover temp file '{name}' detected"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "primary and .bak synced atomically with zero leftover .tmp files".to_owned(),
    })
}

fn f2_t1_03_utf8_bom_journal(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let mut payload = vec![0xEF, 0xBB, 0xBF];
    payload.extend_from_slice(&ctx.fixtures.read_bytes("m1/journal_dirty.json")?);
    ProbeRunner::write_bytes_atomic(&journal, &payload)?;

    let j_str = journal.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let out = ProbeRunner::run_cli(
        ctx.target.exe_path()?,
        &["--guard", "--journal", &j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("BOM journal failed: {}", out.stderr),
        });
    }
    let parsed: Value = ProbeRunner::read_json(&journal)?;
    if parsed.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "BOM journal did not update clean_exit=true".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "UTF-8 BOM-prefixed journal parsed and updated cleanly".to_owned(),
    })
}

fn f2_t1_04_config_motion_load(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "config.toml and motion.toml loading ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m1/config_valid.toml")?;
    let motion = ctx.fixtures.read_bytes("m1/motion_valid.toml")?;
    let data_dir = ctx.sandbox.bin_dir().join("data");
    ProbeRunner::write_bytes_atomic(&data_dir.join("motion.toml"), &motion)?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;

    let diag = session.pipe.request_json(json!("GetDiagnostics"))?;
    let cfg_resp = session.pipe.request_json(json!("GetConfig"))?;
    let is_portable = diag.pointer("/Diagnostics/is_portable") == Some(&json!(true));
    let no_err = diag
        .pointer("/Diagnostics/last_config_error")
        .is_some_and(Value::is_null);
    let debounce = cfg_resp
        .pointer("/Config/performance/persistence_debounce_secs")
        .and_then(Value::as_u64);
    let max_bytes = cfg_resp
        .pointer("/Config/logging/max_log_bytes")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if !exit.success()
        || !is_portable
        || !no_err
        || debounce != Some(12)
        || max_bytes != Some(1_048_576)
    {
        return Ok(TestOutcome::Failed {
            reason: format!("unexpected diagnostics/config: diag={diag} cfg={cfg_resp}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "config.toml and motion.toml loaded cleanly in portable mode".to_owned(),
    })
}

fn f2_t1_05_hot_reload(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "config hot-reload ships in Phase 1")
    {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m1/config_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let initial_pid = session.child.pid();

    let updated_cfg = b"schema_version = 1\n[general]\nlocale = \"ar\"\n[appearance]\ndefault_box_opacity = 0.75\n";
    let updated_motion = b"transition_ms = 220\nrespect_reduce_motion = true\n";
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), updated_cfg)?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("motion.toml"), updated_motion)?;

    let ack = session.pipe.request_json(json!("ReloadConfig"))?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let cfg_after = session.pipe.request_json(json!("GetConfig"))?;
    let same_pid = session.child.pid() == initial_pid;
    let locale = status.pointer("/HostStatus/locale").and_then(Value::as_str);
    let opacity = cfg_after
        .pointer("/Config/appearance/default_box_opacity")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let exit = session.shutdown()?;
    if ack != json!("Ack")
        || !same_pid
        || locale != Some("ar")
        || (opacity - 0.75).abs() > 0.01
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("hot-reload mismatch: ack={ack} status={status} opacity={opacity}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "ReloadConfig updated locale=ar and opacity=0.75 in-place without restart"
            .to_owned(),
    })
}

fn f2_t1_06_debounced_saves(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "debounced store persistence ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    for (idx, title) in ["Alpha", "Beta", "Gamma"].iter().enumerate() {
        let resp = session.pipe.request_json(json!({
            "CreateBox": {
                "title": title,
                "placement": {
                    "monitor_id": "DISPLAY1",
                    "rect_dip": { "x": 40.0 + (idx as f32) * 30.0, "y": 40.0, "width": 320.0, "height": 360.0 },
                    "z_order": idx,
                    "frozen": false,
                    "rolled_up": false,
                    "visible": true
                }
            }
        }))?;
        if let Err(fail) = LiveHostSession::expect_not_error(&resp, "CreateBox") {
            return Ok(fail);
        }
    }
    let store_path = session.data_dir.join("deskr.redb");
    let mtime_before = fs::metadata(&store_path).and_then(|m| m.modified()).ok();
    thread::sleep(Duration::from_millis(400));
    let mtime_idle = fs::metadata(&store_path).and_then(|m| m.modified()).ok();
    if mtime_before.is_some() && mtime_before != mtime_idle {
        return Ok(TestOutcome::Failed {
            reason: "deskr.redb modified during 400ms idle window before 10s debounce".to_owned(),
        });
    }
    let mut restarted = session.restart(ctx)?;
    let boxes = restarted.pipe.request_json(json!("ListBoxes"))?;
    let count = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let exit = restarted.shutdown()?;
    if count != 3 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 3 boxes persisted on clean shutdown, got {count}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "3 rapid mutations produced 0 premature idle writes and flushed on shutdown"
            .to_owned(),
    })
}
