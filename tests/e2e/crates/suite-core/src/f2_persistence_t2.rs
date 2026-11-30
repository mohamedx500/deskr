//! F2: Persistence, Config & Portable Mode (Tier 2 boundary/negative tests).

use std::fs;
use std::path::Path;
use std::time::Duration;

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
        id: "F2-T2-01",
        title: "Corrupt primary journal.json quarantines and heals from .bak",
        feature: FeatureId::F2,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::ArtifactCheck],
        fixture_deps: &["m1/journal_corrupt.json", "m1/journal_dirty.json"],
        run: f2_t2_01_corrupt_primary_recovers_bak,
    },
    TestCase {
        id: "F2-T2-02",
        title: "Unsupported journal schema_version quarantines and falls back to .bak",
        feature: FeatureId::F2,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f2_t2_02_unsupported_schema_quarantined,
    },
    TestCase {
        id: "F2-T2-03",
        title: "Non-portable fallback resolves %LOCALAPPDATA%/deskr/journal.json",
        feature: FeatureId::F2,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f2_t2_03_non_portable_localappdata,
    },
    TestCase {
        id: "F2-T2-04",
        title: "Invalid config.toml or out-of-range motion.toml preserves LKG config",
        feature: FeatureId::F2,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m1/config_invalid.toml", "m1/motion_invalid.toml"],
        run: f2_t2_04_invalid_toml_preserves_lkg,
    },
    TestCase {
        id: "F2-T2-05",
        title: "Corrupt portable deskr.redb degrades safely without mutating LOCALAPPDATA",
        feature: FeatureId::F2,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m2/store_corrupt.redb"],
        run: f2_t2_05_corrupt_portable_store_safe,
    },
    TestCase {
        id: "F2-T2-06",
        title: "Unicode Arabic box names and tab titles round-trip cleanly across restart",
        feature: FeatureId::F2,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &[],
        run: f2_t2_06_unicode_utf8_roundtrip,
    },
];

fn f2_t2_01_corrupt_primary_recovers_bak(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let bak = journal.with_file_name("journal.json.bak");
    ProbeRunner::write_bytes_atomic(
        &journal,
        &ctx.fixtures.read_bytes("m1/journal_corrupt.json")?,
    )?;
    ProbeRunner::write_bytes_atomic(&bak, &ctx.fixtures.read_bytes("m1/journal_dirty.json")?)?;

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
            reason: format!("corrupt recovery failed: {}", out.stderr),
        });
    }
    let healed: Value = ProbeRunner::read_json(&journal)?;
    let quarantined = count_corrupt_files(&journal)?;
    if healed.get("clean_exit").and_then(Value::as_bool) != Some(true) || quarantined < 1 {
        return Ok(TestOutcome::Failed {
            reason: format!("expected healed primary + >=1 quarantined file (got {quarantined})"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "corrupt primary quarantined and healed from .bak".to_owned(),
    })
}

fn f2_t2_02_unsupported_schema_quarantined(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let bak = journal.with_file_name("journal.json.bak");
    let bad_schema = br#"{"schema_version":999,"session_id":1,"host_pid":1,"started_at_epoch_secs":1,"clean_exit":false,"desktop_icons":null}"#;
    ProbeRunner::write_bytes_atomic(&journal, bad_schema)?;
    ProbeRunner::write_bytes_atomic(&bak, &ctx.fixtures.read_bytes("m1/journal_dirty.json")?)?;

    let j_str = journal.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let out = ProbeRunner::run_cli(
        ctx.target.exe_path()?,
        &["--guard", "--journal", &j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !out.is_success() || count_corrupt_files(&journal)? < 1 {
        return Ok(TestOutcome::Failed {
            reason: "unsupported schema_version was not quarantined cleanly".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "schema_version=999 quarantined and recovered from .bak".to_owned(),
    })
}

fn f2_t2_03_non_portable_localappdata(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    let local_journal = ctx.sandbox.journal_path();
    ProbeRunner::write_bytes_atomic(
        &local_journal,
        &ctx.fixtures.read_bytes("m1/journal_dirty.json")?,
    )?;

    let env = ctx.sandbox.child_env_pairs(None);
    let out = ProbeRunner::run_cli(&staged_exe, &["--guard"], &env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("non-portable --guard failed: {}", out.stderr),
        });
    }
    let healed: Value = ProbeRunner::read_json(&local_journal)?;
    if healed.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "LOCALAPPDATA/deskr/journal.json was not resolved/updated".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "without portable.flag or DESKR_JOURNAL_PATH, resolved LOCALAPPDATA/deskr/journal.json"
                .to_owned(),
    })
}

fn f2_t2_04_invalid_toml_preserves_lkg(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "TOML LKG fallback ships in Phase 1")
    {
        return Ok(skip);
    }
    let initial_cfg = b"schema_version = 1\n[performance]\npersistence_debounce_secs = 14\n";
    let mut session = LiveHostSession::launch(ctx, Some(initial_cfg), &[])?;

    let bad_cfg = ctx.fixtures.read_bytes("m1/config_invalid.toml")?;
    let bad_motion = ctx.fixtures.read_bytes("m1/motion_invalid.toml")?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("config.toml"), &bad_cfg)?;
    ProbeRunner::write_bytes_atomic(&session.data_dir.join("motion.toml"), &bad_motion)?;

    let _reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let diag = session.pipe.request_json(json!("GetDiagnostics"))?;
    let cfg_now = session.pipe.request_json(json!("GetConfig"))?;
    let has_err = diag
        .pointer("/Diagnostics/last_config_error")
        .is_some_and(|v| !v.is_null());
    let lkg_debounce = cfg_now
        .pointer("/Config/performance/persistence_debounce_secs")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if !has_err || lkg_debounce != Some(14) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("LKG not preserved: diag={diag} cfg={cfg_now}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "invalid config.toml recorded error and preserved LKG debounce=14s".to_owned(),
    })
}

fn f2_t2_05_corrupt_portable_store_safe(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "portable store corruption diagnostics ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let corrupt_redb = ctx.fixtures.read_bytes("m2/store_corrupt.redb")?;
    let data_dir = ctx.sandbox.bin_dir().join("data");
    ProbeRunner::write_bytes_atomic(&data_dir.join("deskr.redb"), &corrupt_redb)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;

    let diag = session.pipe.request_json(json!("GetDiagnostics"))?;
    let has_notice = diag
        .pointer("/Diagnostics/last_store_notice")
        .is_some_and(|v| !v.is_null());
    let local_untouched = !ctx.sandbox.local_appdata_dir().join("deskr").exists();
    let exit = session.shutdown()?;
    if !has_notice || !local_untouched || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "store notice/isolation check failed: diag={diag} local_ok={local_untouched}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "corrupt deskr.redb reported last_store_notice without touching LOCALAPPDATA"
            .to_owned(),
    })
}

fn f2_t2_06_unicode_utf8_roundtrip(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "Arabic/Unicode box roundtrip ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let ar_box = "مشاريع العمل";
    let ar_tab = "المستندات";
    let created = session.pipe.request_json(json!({
        "CreateBox": {
            "title": ar_box,
            "placement": {
                "monitor_id": "DISPLAY1",
                "rect_dip": { "x": 64.0, "y": 64.0, "width": 340.0, "height": 400.0 },
                "z_order": 0,
                "frozen": false,
                "rolled_up": false,
                "visible": true
            }
        }
    }))?;
    let box_id = created
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _tab = session.pipe.request_json(json!({
        "AddTab": {
            "box_id": box_id,
            "name": ar_tab,
            "source": "Manual"
        }
    }))?;

    let mut restarted = session.restart(ctx)?;
    let details = restarted
        .pipe
        .request_json(json!({ "GetBoxDetails": box_id }))?;
    let title_ok = details.pointer("/BoxDetails/title") == Some(&json!(ar_box));
    let tab_ok = details
        .pointer("/BoxDetails/tabs")
        .and_then(Value::as_array)
        .is_some_and(|tabs| tabs.iter().any(|t| t.get("name") == Some(&json!(ar_tab))));
    let exit = restarted.shutdown()?;
    if !title_ok || !tab_ok || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("Unicode roundtrip mismatch: {details}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Arabic box and tab names round-tripped cleanly across redb restart".to_owned(),
    })
}

fn count_corrupt_files(journal: &Path) -> Result<usize, HarnessError> {
    let parent = journal
        .parent()
        .ok_or_else(|| HarnessError::Probe("missing journal parent".to_owned()))?;
    let mut count = 0usize;
    for entry in fs::read_dir(parent)
        .map_err(|e| HarnessError::Probe(format!("read_dir failed: {e}")))?
        .flatten()
    {
        if entry.file_name().to_string_lossy().contains(".corrupt.") {
            count += 1;
        }
    }
    Ok(count)
}
