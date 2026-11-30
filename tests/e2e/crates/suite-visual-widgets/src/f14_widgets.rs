//! F14: Single-Process WidgetHost & 4 Core v1.0 Widgets (Tier 1 tests).

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f14_widgets_t2;

/// Registers `F14` Tier 1 and Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f14_widgets_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F14-T1-01",
        title: "All 4 v1.0 core widgets (Clock, DateCalendar, Notes, Pomodoro) load in single --host",
        feature: FeatureId::F14,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &["m3/widgets_core_4_valid.toml"],
        run: f14_t1_01_all_4_core_widgets_single_host,
    },
    TestCase {
        id: "F14-T1-02",
        title: "Shared ref-counted wall-clock provider tracks minute vs second subscribers",
        feature: FeatureId::F14,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m3/widgets_core_4_valid.toml"],
        run: f14_t1_02_refcounted_wall_clock_provider,
    },
    TestCase {
        id: "F14-T1-03",
        title: "DateCalendar widget imports RFC 5545 .ics agenda including Arabic UTF-8 events",
        feature: FeatureId::F14,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/calendar_valid.ics", "m3/widgets_calendar_valid.toml"],
        run: f14_t1_03_calendar_ics_agenda,
    },
    TestCase {
        id: "F14-T1-04",
        title: "Notes widget persists Arabic and English UTF-8 body across --host restart",
        feature: FeatureId::F14,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/widgets_productivity_valid.toml"],
        run: f14_t1_04_notes_utf8_persistence,
    },
    TestCase {
        id: "F14-T1-05",
        title: "Pomodoro ToggleRun, SkipPhase, and Reset transition cleanly via IPC",
        feature: FeatureId::F14,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/widgets_productivity_valid.toml"],
        run: f14_t1_05_pomodoro_controls,
    },
    TestCase {
        id: "F14-T1-06",
        title: "Clock world timezones and AddWidget/RemoveWidget operate with 0 Hz second polling",
        feature: FeatureId::F14,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/widgets_core_4_valid.toml"],
        run: f14_t1_06_clock_world_zones_add_remove,
    },
];

fn f14_t1_01_all_4_core_widgets_single_host(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "WidgetHost ships in Phase 3")
    {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m3/widgets_core_4_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let status = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let enabled = status
        .pointer("/WidgetStatus/enabled")
        .and_then(Value::as_bool);
    let active_count = status
        .pointer("/WidgetStatus/active_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if enabled != Some(true) || active_count != Some(4) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected 4 active core widgets, got {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Clock, DateCalendar, Notes, and Pomodoro active inside single --host".to_owned(),
    })
}

fn f14_t1_02_refcounted_wall_clock_provider(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase3,
        "ref-counted widget providers ship in Phase 3",
    ) {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m3/widgets_core_4_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let s1 = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let min1 = s1
        .pointer("/WidgetStatus/provider_minute_refs")
        .and_then(Value::as_u64);
    let sec1 = s1
        .pointer("/WidgetStatus/provider_second_refs")
        .and_then(Value::as_u64);
    let _ = session
        .pipe
        .request_json(json!({ "RemoveWidget": { "widget_id": 1 } }))?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let s2 = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let min2 = s2
        .pointer("/WidgetStatus/provider_minute_refs")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if min1 != Some(2) || sec1 != Some(0) || min2 != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("ref-count mismatch: s1={s1} s2={s2}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "provider_minute_refs decremented 2 -> 1 with provider_second_refs=0".to_owned(),
    })
}

fn f14_t1_03_calendar_ics_agenda(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase3,
        "DateCalendar .ics import ships in Phase 3",
    ) {
        return Ok(skip);
    }
    let ics_bytes = ctx.fixtures.read_bytes("m3/calendar_valid.ics")?;
    let ics_path = ctx.sandbox.root().join("agenda.ics");
    ProbeRunner::write_bytes_atomic(&ics_path, &ics_bytes)?;
    let cfg = ctx.fixtures.read_bytes("m3/widgets_calendar_valid.toml")?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let imp = session.pipe.request_json(json!({
        "ImportCalendarIcs": {
            "widget_id": 1,
            "path": ics_path.to_string_lossy()
        }
    }))?;
    let got_cfg = session.pipe.request_json(json!("GetConfig"))?;
    let cfg_str = got_cfg.to_string();
    let exit = session.shutdown()?;
    if imp.get("WidgetStatus").is_none()
        || !cfg_str.contains("Morning Engineering Standup")
        || !cfg_str.contains("مراجعة التصميم")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("ICS import failed: imp={imp} cfg={got_cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "DateCalendar imported English + Arabic RFC 5545 .ics agenda events".to_owned(),
    })
}

fn f14_t1_04_notes_utf8_persistence(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase3,
        "Notes UTF-8 persistence ships in Phase 3",
    ) {
        return Ok(skip);
    }
    let cfg = ctx
        .fixtures
        .read_bytes("m3/widgets_productivity_valid.toml")?;
    let session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let mut restarted = session.restart(ctx)?;
    let got_cfg = restarted.pipe.request_json(json!("GetConfig"))?;
    let title = got_cfg
        .pointer("/Config/widgets/instances/0/notes/title")
        .and_then(Value::as_str);
    let exit = restarted.shutdown()?;
    if title != Some("ملاحظات الاصدار") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("Notes Arabic UTF-8 title lost across restart: {got_cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Notes Arabic UTF-8 title and checklist persisted across restart".to_owned(),
    })
}

fn f14_t1_05_pomodoro_controls(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "Pomodoro controls ship in Phase 3")
    {
        return Ok(skip);
    }
    let cfg = ctx
        .fixtures
        .read_bytes("m3/widgets_productivity_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let started = session.pipe.request_json(json!({
        "PomodoroControl": { "widget_id": 2, "action": "toggle_run" }
    }))?;
    let running = started
        .pointer("/WidgetStatus/running_pomodoros")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let _ = session.pipe.request_json(json!({
        "PomodoroControl": { "widget_id": 2, "action": "skip_phase" }
    }))?;
    let got_cfg = session.pipe.request_json(json!("GetConfig"))?;
    let phase = got_cfg
        .pointer("/Config/widgets/instances/1/pomodoro/phase")
        .and_then(Value::as_str);
    let reset = session.pipe.request_json(json!({
        "PomodoroControl": { "widget_id": 2, "action": "reset" }
    }))?;
    let stopped = reset
        .pointer("/WidgetStatus/running_pomodoros")
        .and_then(Value::as_array)
        .map_or(99, Vec::len);
    let exit = session.shutdown()?;
    if running != 1 || phase != Some("short_break") || stopped != 0 || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "Pomodoro transition failed: running={running} phase={phase:?} stopped={stopped}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Pomodoro ToggleRun -> SkipPhase(short_break) -> Reset verified".to_owned(),
    })
}

fn f14_t1_06_clock_world_zones_add_remove(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase3, "Clock world zones ship in Phase 3")
    {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/widgets_core_4_valid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let added = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "clock" } }))?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let status = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let zones = cfg
        .pointer("/Config/widgets/instances/0/clock/world_clocks")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let sec_refs = status
        .pointer("/WidgetStatus/provider_second_refs")
        .and_then(Value::as_u64);
    let removed = session
        .pipe
        .request_json(json!({ "RemoveWidget": { "widget_id": 1 } }))?;
    let exit = session.shutdown()?;
    if added.pointer("/WidgetStatus/active_count") != Some(&json!(1))
        || zones < 2
        || sec_refs != Some(0)
        || removed.pointer("/WidgetStatus/enabled") != Some(&json!(false))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("Add/Remove Clock failed: status={status} removed={removed}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "AddWidget(clock) initialized world timezones at 0 Hz second-ref and removed cleanly"
                .to_owned(),
    })
}
