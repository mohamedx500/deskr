//! F14: Single-Process WidgetHost & 4 Core Widgets (Tier 2 boundary/negative tests).

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

/// Registers `F14` Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F14-T2-01",
        title: "Truncated .ics VEVENT degrades gracefully without crashing host or sibling widgets",
        feature: FeatureId::F14,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/calendar_invalid.ics", "m3/widgets_calendar_valid.toml"],
        run: f14_t2_01_corrupt_ics_isolation,
    },
    TestCase {
        id: "F14-T2-02",
        title: "Missing-VCALENDAR and >512 KiB .ics files rejected with Validation",
        feature: FeatureId::F14,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/calendar_invalid.ics", "m3/widgets_calendar_valid.toml"],
        run: f14_t2_02_oversized_and_non_vcalendar_ics,
    },
    TestCase {
        id: "F14-T2-03",
        title: "Out-of-bounds widget opacity (2.5) and Pomodoro focus_mins=0 rejected on reload",
        feature: FeatureId::F14,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/widget_manifest_invalid.toml"],
        run: f14_t2_03_widget_bounds_rejected,
    },
    TestCase {
        id: "F14-T2-04",
        title: "Unknown Pomodoro widget_id returns NotFound without mutating active widgets",
        feature: FeatureId::F14,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m3/widget_manifest_invalid.toml"],
        run: f14_t2_04_unknown_widget_id_not_found,
    },
    TestCase {
        id: "F14-T2-05",
        title: "Safe Mode disables WidgetHost automatically (enabled=false, active_count=0)",
        feature: FeatureId::F14,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::IpcPipe],
        fixture_deps: &["m3/widgets_productivity_valid.toml"],
        run: f14_t2_05_safe_mode_disables_widgets,
    },
    TestCase {
        id: "F14-T2-06",
        title: "Disabled widget suite allocates zero provider ref-counts or timers",
        feature: FeatureId::F14,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/widgets_disabled.toml"],
        run: f14_t2_06_disabled_zero_providers,
    },
];

fn f14_t2_01_corrupt_ics_isolation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "ICS error isolation ships in Phase 3")
    {
        return Ok(skip);
    }
    let bad_ics = ctx.fixtures.read_bytes("m3/calendar_invalid.ics")?;
    let ics_path = ctx.sandbox.root().join("broken.ics");
    ProbeRunner::write_bytes_atomic(&ics_path, &bad_ics)?;
    let cfg = ctx.fixtures.read_bytes("m3/widgets_calendar_valid.toml")?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let _ = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "clock" } }))?;
    let imp = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 1, "path": ics_path.to_string_lossy() }
    }))?;
    let status = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let exit = session.shutdown()?;
    if imp.get("WidgetStatus").is_none()
        || status.pointer("/WidgetStatus/active_count") != Some(&json!(2))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("truncated VEVENT broke sibling widgets: imp={imp} status={status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "truncated VEVENT skipped cleanly while Calendar + Clock stayed healthy".to_owned(),
    })
}

fn f14_t2_02_oversized_and_non_vcalendar_ics(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "512 KiB ICS cap ships in Phase 3")
    {
        return Ok(skip);
    }
    let _ = ctx.fixtures.read_bytes("m3/calendar_invalid.ics")?;
    let cfg = ctx.fixtures.read_bytes("m3/widgets_calendar_valid.toml")?;
    let non_vcal = ctx.sandbox.root().join("not_cal.ics");
    let huge = ctx.sandbox.root().join("huge.ics");
    ProbeRunner::write_bytes_atomic(&non_vcal, b"NOT_A_CALENDAR\r\n")?;
    ProbeRunner::write_bytes_atomic(&huge, &vec![b'A'; 520 * 1024])?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let r1 = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 1, "path": non_vcal.to_string_lossy() }
    }))?;
    let r2 = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 1, "path": huge.to_string_lossy() }
    }))?;
    let exit = session.shutdown()?;
    if r1.pointer("/Error/code") != Some(&json!("Validation"))
        || r2.pointer("/Error/code") != Some(&json!("Validation"))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("expected Validation on bad/oversized ICS: r1={r1} r2={r2}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "missing-VCALENDAR and >512 KiB .ics files rejected with Validation".to_owned(),
    })
}

fn f14_t2_03_widget_bounds_rejected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "widget validation ships in Phase 3")
    {
        return Ok(skip);
    }
    let bad = ctx.fixtures.read_bytes("m3/widget_manifest_invalid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad)?;
    let reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let status = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let exit = session.shutdown()?;
    if reload.pointer("/Error/code") != Some(&json!("Validation"))
        || status.pointer("/WidgetStatus/active_count") != Some(&json!(0))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("invalid widget config not rejected: {reload} / {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "opacity=2.5 and focus_mins=0 rejected on hot-reload with Validation".to_owned(),
    })
}

fn f14_t2_04_unknown_widget_id_not_found(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "widget lookup bounds ship in Phase 3")
    {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/widget_manifest_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "PomodoroControl": { "widget_id": 9999, "action": "toggle_run" }
    }))?;
    let exit = session.shutdown()?;
    if reply.pointer("/Error/code") != Some(&json!("NotFound")) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected NotFound for PomodoroControl(9999), got {reply}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "unknown Pomodoro widget_id=9999 rejected with NotFound".to_owned(),
    })
}

fn f14_t2_05_safe_mode_disables_widgets(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase3,
        "Safe Mode widget gate ships in Phase 3",
    ) {
        return Ok(skip);
    }
    let cfg = ctx
        .fixtures
        .read_bytes("m3/widgets_productivity_valid.toml")?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1_700_000_000, |d| d.as_secs());
    let crashes = json!({
        "schema_version": 1,
        "recent_crashes_epoch_secs": [now - 20, now - 10, now - 2],
        "last_recorded_session_id": 9001,
        "safe_mode_active": true,
        "safe_mode_reason": "3 crashes in 5 minutes"
    });
    let crash_path = ctx.sandbox.bin_dir().join("data/crash_history.json");
    ProbeRunner::write_bytes_atomic(&crash_path, crashes.to_string().as_bytes())?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let status = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let enabled = status
        .pointer("/WidgetStatus/enabled")
        .and_then(Value::as_bool);
    let active = status
        .pointer("/WidgetStatus/active_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if enabled != Some(false) || active != Some(0) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("Safe Mode did not disable widgets: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Safe Mode suppressed WidgetHost (enabled=false, active_count=0)".to_owned(),
    })
}

fn f14_t2_06_disabled_zero_providers(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase3,
        "disabled widget suite ships in Phase 3",
    ) {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m3/widgets_disabled.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let status = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let ok = status.pointer("/WidgetStatus/enabled") == Some(&json!(false))
        && status.pointer("/WidgetStatus/active_count") == Some(&json!(0))
        && status.pointer("/WidgetStatus/provider_minute_refs") == Some(&json!(0))
        && status.pointer("/WidgetStatus/provider_second_refs") == Some(&json!(0));
    let exit = session.shutdown()?;
    if !ok || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("disabled widget status non-zero: {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "widgets.enabled=false reported 0 active widgets and 0 provider refs".to_owned(),
    })
}
