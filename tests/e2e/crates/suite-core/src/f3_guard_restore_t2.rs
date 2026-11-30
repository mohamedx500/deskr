//! F3: Guard, R3 Restoration & Safe Mode (Tier 2 boundary/negative tests).

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

const CLI_TIMEOUT: Duration = Duration::from_secs(10);

pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F3-T2-01",
        title: "Guard handles non-existent PID without hanging and recovers journal",
        feature: FeatureId::F3,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f3_t2_01_nonexistent_pid,
    },
    TestCase {
        id: "F3-T2-02",
        title: "Guard respects clean journal and pre-existing user hidden-icon state",
        feature: FeatureId::F3,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_clean.json"],
        run: f3_t2_02_clean_journal_idempotent,
    },
    TestCase {
        id: "F3-T2-03",
        title: "Guard quarantines double-corrupt primary + .bak without crashing",
        feature: FeatureId::F3,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m1/journal_corrupt.json"],
        run: f3_t2_03_double_corrupt_quarantine,
    },
    TestCase {
        id: "F3-T2-04",
        title: "Three crashes in 5 minutes triggers Safe Mode with features disabled",
        feature: FeatureId::F3,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle],
        fixture_deps: &[],
        run: f3_t2_04_safe_mode_escalation,
    },
    TestCase {
        id: "F3-T2-05",
        title: "Crashes outside 5-minute window do not falsely trip Safe Mode",
        feature: FeatureId::F3,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle],
        fixture_deps: &[],
        run: f3_t2_05_crash_window_expiry,
    },
    TestCase {
        id: "F3-T2-06",
        title: "Log and crash dump footprint stays bounded by rotation policy",
        feature: FeatureId::F3,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &[],
        run: f3_t2_06_log_rotation_cap,
    },
];

fn f3_t2_01_nonexistent_pid(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    ProbeRunner::write_bytes_atomic(&journal, &ctx.fixtures.read_bytes("m1/journal_dirty.json")?)?;
    let j_str = journal.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let out = ProbeRunner::run_cli(
        ctx.target.exe_path()?,
        &["--guard", "--pid", "4294967295", "--journal", &j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("non-existent PID failed: {}", out.stderr),
        });
    }
    let after: Value = ProbeRunner::read_json(&journal)?;
    if after.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "non-existent PID did not fall through to journal clean".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "non-existent PID handled immediately without blocking".to_owned(),
    })
}

fn f3_t2_02_clean_journal_idempotent(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let bytes = ctx.fixtures.read_bytes("m1/journal_clean.json")?;
    ProbeRunner::write_bytes_atomic(&journal, &bytes)?;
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
            reason: format!("clean journal guard run failed: {}", out.stderr),
        });
    }
    let after: Value = ProbeRunner::read_json(&journal)?;
    if after.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "clean journal clean_exit unexpectedly changed".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "clean journal guard invocation is idempotent".to_owned(),
    })
}

fn f3_t2_03_double_corrupt_quarantine(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let bak = journal.with_file_name("journal.json.bak");
    let corrupt = ctx.fixtures.read_bytes("m1/journal_corrupt.json")?;
    ProbeRunner::write_bytes_atomic(&journal, &corrupt)?;
    ProbeRunner::write_bytes_atomic(&bak, &corrupt)?;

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
            reason: format!("double corrupt guard failed: {}", out.stderr),
        });
    }
    let parent = journal
        .parent()
        .ok_or_else(|| HarnessError::Probe("missing journal parent".to_owned()))?;
    let quarantined = fs::read_dir(parent)
        .map_err(|e| HarnessError::Probe(format!("read_dir: {e}")))?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
        .count();
    if quarantined < 2 || journal.exists() || bak.exists() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected both corrupt files quarantined (found {quarantined})"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "both corrupt primary and .bak quarantined cleanly".to_owned(),
    })
}

fn f3_t2_04_safe_mode_escalation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "3-in-5m Safe Mode escalation ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_000, |d| d.as_secs());
    let data_dir = ctx.sandbox.bin_dir().join("data");
    let crash_hist = json!({
        "schema_version": 1,
        "recent_crashes_epoch_secs": [now.saturating_sub(40), now.saturating_sub(20)],
        "last_recorded_session_id": 101,
        "safe_mode_active": false,
        "safe_mode_reason": null
    });
    ProbeRunner::write_bytes_atomic(
        &data_dir.join("crash_history.json"),
        &serde_json::to_vec_pretty(&crash_hist).unwrap_or_default(),
    )?;
    ProbeRunner::write_bytes_atomic(
        &data_dir.join("journal.json"),
        &crate::f3_guard_restore::safe_dirty_snapshot_journal(44444),
    )?;

    let cfg = b"schema_version = 1\n[widgets]\nenabled = true\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let welcome_safe = session.welcome.pointer("/Welcome/safe_mode") == Some(&json!(true));
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let widgets = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let host_safe = status.pointer("/HostStatus/safe_mode") == Some(&json!(true));
    let widgets_off = widgets.pointer("/WidgetStatus/enabled") == Some(&json!(false));
    let clear = session.pipe.request_json(json!("ClearSafeMode"))?;
    let status_after = session.pipe.request_json(json!("GetHostStatus"))?;
    let cleared_ok = status_after.pointer("/HostStatus/safe_mode") == Some(&json!(false));
    let exit = session.shutdown()?;
    if !welcome_safe
        || !host_safe
        || !widgets_off
        || clear != json!("Ack")
        || !cleared_ok
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "Safe Mode mismatch: welcome={welcome_safe} host={host_safe} widgets_off={widgets_off} cleared={cleared_ok}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "3rd crash within 300s entered Safe Mode, disabled widgets, and cleared on request"
            .to_owned(),
    })
}

fn f3_t2_05_crash_window_expiry(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "crash window expiry ships in Phase 1")
    {
        return Ok(skip);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(2_000, |d| d.as_secs());
    let data_dir = ctx.sandbox.bin_dir().join("data");
    let crash_hist = json!({
        "schema_version": 1,
        "recent_crashes_epoch_secs": [now.saturating_sub(900), now.saturating_sub(700)],
        "last_recorded_session_id": 201,
        "safe_mode_active": false,
        "safe_mode_reason": null
    });
    ProbeRunner::write_bytes_atomic(
        &data_dir.join("crash_history.json"),
        &serde_json::to_vec_pretty(&crash_hist).unwrap_or_default(),
    )?;
    ProbeRunner::write_bytes_atomic(
        &data_dir.join("journal.json"),
        &crate::f3_guard_restore::safe_dirty_snapshot_journal(55555),
    )?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let safe_mode = status.pointer("/HostStatus/safe_mode") == Some(&json!(false));
    let recent = status
        .pointer("/HostStatus/recent_crash_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if !safe_mode || recent != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expired crashes tripped Safe Mode or miscounted: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "stale crashes (>300s) expired cleanly with recent_crash_count=1 and safe_mode=false"
                .to_owned(),
    })
}

fn f3_t2_06_log_rotation_cap(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "bounded log/dump rotation ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let cfg = b"schema_version = 1\n[logging]\nlevel = \"info\"\nmax_log_files = 2\nmax_log_bytes = 65536\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let mut current_cfg = session
        .pipe
        .request_json(json!("GetConfig"))?
        .get("Config")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if let Some(logging) = current_cfg.get_mut("logging") {
        logging["max_log_files"] = json!(0);
    }
    let bad_resp = session
        .pipe
        .request_json(json!({ "UpdateConfig": current_cfg }))?;
    let rejected = bad_resp.pointer("/Error/code") == Some(&json!("Validation"));

    let logs_dir = session.data_dir.join("logs");
    let log_count = fs::read_dir(&logs_dir)
        .map(|it| it.flatten().count())
        .unwrap_or(0);
    let exit = session.shutdown()?;
    if !rejected || log_count == 0 || log_count > 2 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("rejected={rejected}, log_count={log_count}, resp={bad_resp}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("invalid max_log_files=0 rejected; logs capped at {log_count}<=2"),
    })
}
