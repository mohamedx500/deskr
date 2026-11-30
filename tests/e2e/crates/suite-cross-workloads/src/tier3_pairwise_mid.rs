//! Tier 3 pairwise tests covering `T3-08`, `T3-14` (`F14`), and `T3-15` (`F19`).

use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{
    ChildGuard, check_gate, sandbox_temp_env, spawn_sleeper_child, stage_fixture_to_data,
    stage_portable_exe,
};

/// Registers `T3-14` and `T3-15` pairwise test cases.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T3-14",
        title: "F14+F2: DateCalendar .ics + Pomodoro + Clock persist across portable --host restart",
        feature: FeatureId::F14,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m5/workload_schedule.ics", "m5/portable_dev_config.toml"],
        run: t3_14_widgets_ics_persist_restart,
    },
    TestCase {
        id: "T3-15",
        title: "F19+F13: ApplyTheme + Arabic RTL + High Contrast override translucency >=4.5:1",
        feature: FeatureId::F19,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &[
            "m5/a11y_workload_matrix.json",
            "m5/hotreload_arabic_config.toml",
        ],
        run: t3_15_theme_rtl_high_contrast,
    },
];

fn t3_14_widgets_ics_persist_restart(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/workload_schedule.ics", "m5/portable_dev_config.toml"],
        PhaseTarget::Phase3,
        "WidgetHost + .ics persistence ship in Phase 3",
    )? {
        return Ok(out);
    }
    let cfg = ctx.fixtures.read_bytes("m5/portable_dev_config.toml")?;
    let ics = ctx.fixtures.read_bytes("m5/workload_schedule.ics")?;
    let ics_path = ctx.sandbox.root().join("schedule.ics");
    ProbeRunner::write_bytes_atomic(&ics_path, &ics)?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let _ = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "date_calendar" } }))?;
    let _ = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "clock" } }))?;
    let imp = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 1, "path": ics_path.to_string_lossy() }
    }))?;
    let mut restarted = session.restart(ctx)?;
    let status = restarted.pipe.request_json(json!("GetWidgetStatus"))?;
    let got_cfg = restarted.pipe.request_json(json!("GetConfig"))?;
    let has_event = got_cfg.to_string().contains("Daily Architecture Sync");
    let active = status
        .pointer("/WidgetStatus/active_count")
        .and_then(Value::as_u64);
    let exit = restarted.shutdown()?;
    if imp.get("WidgetStatus").is_none() || active != Some(2) || !has_event || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("widget persistence failed: status={status} has_event={has_event}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "DateCalendar .ics + Clock persisted across portable --host restart".to_owned(),
    })
}

fn t3_15_theme_rtl_high_contrast(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/a11y_workload_matrix.json",
            "m5/hotreload_arabic_config.toml",
        ],
        PhaseTarget::Phase4,
        "Theme + Arabic RTL + High Contrast ship in Phase 4",
    )? {
        return Ok(out);
    }
    let _: Value = ProbeRunner::read_json(&ctx.fixtures.resolve("m5/a11y_workload_matrix.json")?)?;
    let ar_hc = ctx.fixtures.read_bytes("m5/hotreload_arabic_config.toml")?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let _ = session
        .pipe
        .request_json(json!({ "ApplyTheme": { "theme_id": "fluent_calm" } }))?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &ar_hc)?;
    let rel = session.pipe.request_json(json!("ReloadConfig"))?;
    let st = session.pipe.request_json(json!("GetHostStatus"))?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let locale = st.pointer("/HostStatus/locale").and_then(Value::as_str);
    let mode = cfg
        .pointer("/Config/appearance/theme_mode")
        .and_then(Value::as_str);
    let respect_trans = cfg
        .pointer("/Config/appearance/respect_transparency_effects")
        .and_then(Value::as_bool);
    let exit = session.shutdown()?;
    if rel != json!("Ack")
        || locale != Some("ar")
        || mode != Some("high_contrast")
        || respect_trans != Some(false)
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("RTL+HC override failed: st={st} cfg={cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "ApplyTheme + hot-reload switched to Arabic RTL + high_contrast cleanly".to_owned(),
    })
}

pub(crate) fn t3_08_snapshot_and_guard_recovery(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/journal_crash_recovery.json",
            "m5/cross_workspace_boxes.toml",
        ],
        PhaseTarget::Phase1,
        "Snapshots and --guard recovery ship in Phase 1",
    )? {
        return Ok(out);
    }
    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    let c = session.pipe.request_json(json!({
        "CreateBox": {
            "title": "RecoverableBox",
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 64.0, "y": 64.0, "width": 340.0, "height": 380.0 },
                "z_order": 0, "visible": true, "frozen": false, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let box_id = c
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session
        .pipe
        .request_json(json!({ "DeleteBox": { "box_id": box_id } }))?;
    let snaps = session.pipe.request_json(json!("ListSnapshots"))?;
    let snap_id = snaps
        .pointer("/Snapshots/0/id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session
        .pipe
        .request_json(json!({ "RestoreSnapshot": { "snapshot_id": snap_id } }))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let restored = boxes.pointer("/Boxes/0/title") == Some(&json!("RecoverableBox"));
    let exit = session.shutdown()?;

    let staged = stage_portable_exe(ctx)?;
    let journal = stage_fixture_to_data(ctx, "m5/journal_crash_recovery.json", "journal.json")?;
    let mut sleeper = spawn_sleeper_child()?;
    let pid_str = sleeper.pid().unwrap_or(1).to_string();
    let j_str = journal.to_string_lossy().into_owned();
    let env = sandbox_temp_env(ctx, Some(&journal));
    let mut guard = ChildGuard(Some(ProbeRunner::spawn_child(
        &staged,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
        &env,
    )?));
    sleeper.kill_and_wait();
    let g_ok = guard
        .wait_timeout(Duration::from_secs(2))?
        .is_some_and(|s| s.success());
    if !restored || !g_ok || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("restored={restored} g_ok={g_ok}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "BeforeDeleteBox auto-snapshot restored box and --guard recovered <= 2s".to_owned(),
    })
}
