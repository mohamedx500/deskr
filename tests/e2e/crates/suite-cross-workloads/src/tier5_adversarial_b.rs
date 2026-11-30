//! Tier 5 adversarial and safety-invariant tests `T5-06`..`T5-10` (`M-Final`).

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{check_gate, collect_files, is_emoji_codepoint};

/// Registers Tier 5 adversarial cases `T5-06`..`T5-10`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T5-06",
        title: "Oversized (>512 KiB) and malformed RFC 5545 .ics rejected without harming siblings",
        feature: FeatureId::F14,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m5/workload_schedule.ics"],
        run: t5_06_oversized_and_malformed_ics,
    },
    TestCase {
        id: "T5-07",
        title: "Double-corrupt deskr.redb + journal.json quarantined and recovered without panic",
        feature: FeatureId::F2,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m5/journal_crash_recovery.json"],
        run: t5_07_double_corrupt_redb_and_journal,
    },
    TestCase {
        id: "T5-08",
        title: "Rapid 3-in-5m crash ring-buffer latches Safe Mode and blocks icon hide/widgets",
        feature: FeatureId::F3,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::IpcPipe],
        fixture_deps: &["m5/journal_crash_recovery.json"],
        run: t5_08_safe_mode_blocks_risky_subsystems,
    },
    TestCase {
        id: "T5-09",
        title: "Surface-verified desktop-icon safety keeps icons visible on 0 or hidden boxes",
        feature: FeatureId::F9,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m5/cross_workspace_boxes.toml"],
        run: t5_09_surface_verified_hidden_boxes_safety,
    },
    TestCase {
        id: "T5-10",
        title: "Repo-wide zero-injection (WINEVENT_OUTOFCONTEXT), zero-emoji, and zero-'!' audit",
        feature: FeatureId::F4,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &["m5/a11y_workload_matrix.json"],
        run: t5_10_repo_wide_safety_and_locale_audit,
    },
];

fn t5_06_oversized_and_malformed_ics(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/workload_schedule.ics"],
        PhaseTarget::Phase3,
        "Adversarial ICS parser ships in Phase 3",
    )? {
        return Ok(out);
    }
    let huge = ctx.sandbox.root().join("t5_huge.ics");
    let bad = ctx.sandbox.root().join("t5_bad.ics");
    ProbeRunner::write_bytes_atomic(&huge, &vec![b'X'; 530 * 1024])?;
    ProbeRunner::write_bytes_atomic(&bad, b" \r\n\tFOLDED_WITHOUT_HEADER\r\n\x00")?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let _ = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "clock" } }))?;
    let _ = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "date_calendar" } }))?;
    let r1 = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 2, "path": huge.to_string_lossy() }
    }))?;
    let r2 = session.pipe.request_json(json!({
        "ImportCalendarIcs": { "widget_id": 2, "path": bad.to_string_lossy() }
    }))?;
    let st = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let exit = session.shutdown()?;
    if r1.pointer("/Error/code") != Some(&json!("Validation"))
        || r2.pointer("/Error/code") != Some(&json!("Validation"))
        || st.pointer("/WidgetStatus/active_count") != Some(&json!(2))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("r1={r1} r2={r2} st={st}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "530 KiB and malformed .ics rejected while Clock + Calendar stayed healthy"
            .to_owned(),
    })
}

fn t5_07_double_corrupt_redb_and_journal(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/journal_crash_recovery.json"],
        PhaseTarget::Phase1,
        "Double-corrupt store + journal recovery ships in Phase 1",
    )? {
        return Ok(out);
    }
    let data_dir = ctx.sandbox.bin_dir().join("data");
    ProbeRunner::write_bytes_atomic(&data_dir.join("deskr.redb"), b"NOT_A_VALID_REDB_HEADER_000")?;
    ProbeRunner::write_bytes_atomic(&data_dir.join("journal.json"), b"{corrupt_journal_json")?;

    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    let diag = session.pipe.request_json(json!("GetDiagnostics"))?;
    let notice_ok = diag
        .pointer("/Diagnostics/last_store_notice")
        .is_some_and(|v| !v.is_null());
    let created = session.pipe.request_json(json!({
        "CreateBox": {
            "title": "SurvivedCorruption",
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 40.0, "y": 40.0, "width": 300.0, "height": 220.0 },
                "z_order": 0, "visible": true, "frozen": false, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let has_quarantine = fs::read_dir(&session.data_dir)
        .map(|it| {
            it.flatten()
                .any(|e| e.file_name().to_string_lossy().contains(".corrupt."))
        })
        .unwrap_or(false);
    let exit = session.shutdown()?;
    if !notice_ok || created.get("BoxCreated").is_none() || !has_quarantine || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("notice_ok={notice_ok} quarantine={has_quarantine} diag={diag}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "double-corrupt deskr.redb + journal.json quarantined and recovered cleanly"
            .to_owned(),
    })
}

fn t5_08_safe_mode_blocks_risky_subsystems(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/journal_crash_recovery.json"],
        PhaseTarget::Phase1,
        "Safe Mode subsystem lockdown ships in Phase 1",
    )? {
        return Ok(out);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1_700_000_000, |d| d.as_secs());
    let crashes = json!({
        "schema_version": 1,
        "recent_crashes_epoch_secs": [now - 40, now - 20, now - 5],
        "last_recorded_session_id": 8080,
        "safe_mode_active": true,
        "safe_mode_reason": "3 crashes within 300s"
    });
    let data_dir = ctx.sandbox.bin_dir().join("data");
    ProbeRunner::write_bytes_atomic(
        &data_dir.join("crash_history.json"),
        crashes.to_string().as_bytes(),
    )?;

    let cfg = b"schema_version = 1\n[widgets]\nenabled = true\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let _ = session
        .pipe
        .request_json(json!({ "AddWidget": { "kind": "clock" } }))?;
    let wst = session.pipe.request_json(json!("GetWidgetStatus"))?;
    let hide_err = session
        .pipe
        .request_json(json!({ "SetDesktopIconsVisible": { "visible": false } }))?;
    let _ = session.pipe.request_json(json!("ClearSafeMode"))?;
    let hst = session.pipe.request_json(json!("GetHostStatus"))?;
    let exit = session.shutdown()?;
    if wst.pointer("/WidgetStatus/enabled") != Some(&json!(false))
        || hide_err.pointer("/Error/code") != Some(&json!("Validation"))
        || hst.pointer("/HostStatus/safe_mode") != Some(&json!(false))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("wst={wst} hide_err={hide_err} hst={hst}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Safe Mode disabled widgets, blocked icon hiding, and cleared via ClearSafeMode"
            .to_owned(),
    })
}

fn t5_09_surface_verified_hidden_boxes_safety(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/cross_workspace_boxes.toml"],
        PhaseTarget::Phase3,
        "Surface-verified desktop icon invariant ships in Phase 3",
    )? {
        return Ok(out);
    }
    let cfg = b"schema_version = 1\n[general]\nhide_desktop_icons = true\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let st0 = session.pipe.request_json(json!("GetHostStatus"))?;
    let hidden_0 = st0
        .pointer("/HostStatus/desktop_icons_hidden")
        .and_then(Value::as_bool);
    let _ = session.pipe.request_json(json!({
        "CreateBox": {
            "title": "GuardBox",
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 40.0, "y": 40.0, "width": 300.0, "height": 220.0 },
                "z_order": 0, "visible": true, "frozen": false, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let _ = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": false } }))?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let st_hidden = session.pipe.request_json(json!("GetHostStatus"))?;
    let hidden_after = st_hidden
        .pointer("/HostStatus/desktop_icons_hidden")
        .and_then(Value::as_bool);
    let exit = session.shutdown()?;
    if hidden_0 != Some(false) || hidden_after != Some(false) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("hidden_0={hidden_0:?} hidden_after={hidden_after:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "desktop_icons_hidden stayed false with 0 boxes and when boxes are hidden"
            .to_owned(),
    })
}

fn t5_10_repo_wide_safety_and_locale_audit(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/a11y_workload_matrix.json"],
        PhaseTarget::Phase0,
        "Repo-wide safety audit runs at Phase 0",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let banned_hook = ["WINEVENT", "INCONTEXT"].join("_");
    let banned_tm = ["dynamic", "island"].join(" ");

    for loc in ["locales/en.toml", "locales/ar.toml"] {
        let txt = fs::read_to_string(root.join(loc))
            .map_err(|e| HarnessError::Probe(format!("read {loc}: {e}")))?;
        if txt.contains('!') || txt.chars().any(is_emoji_codepoint) {
            return Ok(TestOutcome::Failed {
                reason: format!("banned '!' or emoji in {loc}"),
            });
        }
    }
    let mut files = Vec::new();
    collect_files(&root.join("crates"), &mut files)?;
    collect_files(&root.join("locales"), &mut files)?;
    for file in files {
        let text = fs::read_to_string(&file)
            .map_err(|e| HarnessError::Probe(format!("read '{}': {e}", file.display())))?;
        if text.contains(&banned_hook)
            || text.to_ascii_lowercase().contains(&banned_tm)
            || text.chars().any(is_emoji_codepoint)
        {
            return Ok(TestOutcome::Failed {
                reason: format!("audit violation in '{}'", file.display()),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "zero in-context hooks, zero emojis, zero '!' in locales, and zero trademarks"
            .to_owned(),
    })
}
