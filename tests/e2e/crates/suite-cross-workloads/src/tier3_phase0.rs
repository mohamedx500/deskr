//! Tier 3 Phase 0 pairwise tests (`T3-01`, `T3-02`, `T3-05`).

use std::fs;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{
    FeatureId, HarnessError, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry, TestCase,
    TestContext, TestOutcome, Tier,
};
use serde_json::Value;

use crate::helpers::{
    CLI_TIMEOUT, collect_files, is_emoji_codepoint, run_xtask, sandbox_temp_env,
    spawn_sleeper_child, stage_fixture_to_data, stage_portable_exe, wcag_contrast_ratio,
};
use crate::ipc_client::run_host_p0_or_p1_clean;

/// Registers Phase 0 Tier 3 pairwise cases (`T3-01`, `T3-02`, `T3-05`).
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T3-01",
        title: "F1+F2: Portable CLI modes isolate state to bin/data with zero temp or LOCALAPPDATA leaks",
        feature: FeatureId::F1,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[
            ProbeMode::Cli,
            ProbeMode::ConfigFile,
            ProbeMode::ArtifactCheck,
        ],
        fixture_deps: &[
            "m5/portable_dev_config.toml",
            "m5/journal_crash_recovery.json",
        ],
        run: t3_01_cli_portable_isolation,
    },
    TestCase {
        id: "T3-02",
        title: "F3+F1: Guard forced-kill recovery <=2s and corrupt primary quarantine with --restore-defaults",
        feature: FeatureId::F3,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[
            ProbeMode::ProcessLifecycle,
            ProbeMode::Cli,
            ProbeMode::ConfigFile,
        ],
        fixture_deps: &["m5/journal_crash_recovery.json"],
        run: t3_02_guard_kill_and_restore_defaults,
    },
    TestCase {
        id: "T3-04",
        title: "F4+F19: Compliance xtask lint-deps, zero emojis/WinEvent, WCAG AA, motion cap, and RTL wiring",
        feature: FeatureId::F4,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::Cli],
        fixture_deps: &["m5/a11y_workload_matrix.json"],
        run: t3_05_compliance_wcag_and_rtl,
    },
];

fn t3_01_cli_portable_isolation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = crate::helpers::check_gate(
        ctx,
        &[
            "m5/portable_dev_config.toml",
            "m5/journal_crash_recovery.json",
        ],
        PhaseTarget::Phase0,
        "Phase 0 CLI isolation",
    )? {
        return Ok(out);
    }
    let cfg_raw = ctx.fixtures.read_text("m5/portable_dev_config.toml")?;
    let _cfg = ProbeRunner::parse_toml_value(&cfg_raw)?;
    let staged_exe = stage_portable_exe(ctx)?;
    let journal = stage_fixture_to_data(ctx, "m5/journal_crash_recovery.json", "journal.json")?;
    let _cfg_dest = stage_fixture_to_data(ctx, "m5/portable_dev_config.toml", "config.toml")?;
    let env = sandbox_temp_env(ctx, None);

    run_host_p0_or_p1_clean(&staged_exe, &env, ctx.target.active_phase())?;
    for args in [
        &["--guard"][..],
        &["--restore-defaults"][..],
        &["--host", "--dry-run"][..],
        &["--worker", "--job", "noop"][..],
        &["--version"][..],
    ] {
        let out = ProbeRunner::run_cli(&staged_exe, args, &env, None, CLI_TIMEOUT)?;
        if !out.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("portable {args:?} failed: {}", out.stderr),
            });
        }
    }
    verify_portable_journal_clean(ctx, &journal)
}

fn verify_portable_journal_clean(
    ctx: &TestContext<'_>,
    journal: &Path,
) -> Result<TestOutcome, HarnessError> {
    let bak = journal.with_file_name("journal.json.bak");
    let j_val: Value = ProbeRunner::read_json(journal)?;
    let b_val: Value = ProbeRunner::read_json(&bak)?;
    if j_val.get("clean_exit").and_then(Value::as_bool) != Some(true) || j_val != b_val {
        return Ok(TestOutcome::Failed {
            reason: "portable journal.json and .bak mismatch or clean_exit != true".to_owned(),
        });
    }
    let data_dir = ctx.sandbox.bin_dir().join("data");
    let has_tmp = fs::read_dir(&data_dir)
        .map_err(|e| HarnessError::Probe(format!("read data_dir: {e}")))?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".tmp."));
    if has_tmp || ctx.sandbox.local_appdata_dir().join("deskr").exists() {
        return Ok(TestOutcome::Failed {
            reason: "leaked .tmp file or touched LOCALAPPDATA\\deskr in portable mode".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "portable CLI modes updated bin/data/journal.json+.bak cleanly with zero leaks"
            .to_owned(),
    })
}

fn t3_02_guard_kill_and_restore_defaults(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = crate::helpers::check_gate(
        ctx,
        &["m5/journal_crash_recovery.json"],
        PhaseTarget::Phase0,
        "Phase 0 guard recovery",
    )? {
        return Ok(out);
    }
    let staged_exe = stage_portable_exe(ctx)?;
    let journal = stage_fixture_to_data(ctx, "m5/journal_crash_recovery.json", "journal.json")?;
    let mut sleeper = spawn_sleeper_child()?;
    let pid = sleeper
        .pid()
        .ok_or_else(|| HarnessError::Probe("missing sleeper PID".to_owned()))?;
    let pid_str = pid.to_string();
    let j_str = journal.to_string_lossy().into_owned();
    let env = sandbox_temp_env(ctx, Some(&journal));
    let mut guard = crate::helpers::ChildGuard(Some(ProbeRunner::spawn_child(
        &staged_exe,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
        &env,
    )?));
    thread::sleep(Duration::from_millis(150));
    if guard.try_wait()?.is_some() {
        return Ok(TestOutcome::Failed {
            reason: "--guard exited prematurely before sleeper termination".to_owned(),
        });
    }
    let t0 = Instant::now();
    sleeper.kill_and_wait();
    let Some(status) = guard.wait_timeout(Duration::from_secs(2))? else {
        return Ok(TestOutcome::Failed {
            reason: "--guard exceeded 2s recovery budget after sleeper kill".to_owned(),
        });
    };
    if !status.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--guard exited with {status} after kill"),
        });
    }
    let after: Value = ProbeRunner::read_json(&journal)?;
    if after.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "--guard did not mark clean_exit=true after kill".to_owned(),
        });
    }
    verify_restore_defaults_quarantine(ctx, &staged_exe, &journal, &j_str, t0.elapsed().as_millis())
}

fn verify_restore_defaults_quarantine(
    ctx: &TestContext<'_>,
    staged_exe: &Path,
    journal: &Path,
    j_str: &str,
    guard_ms: u128,
) -> Result<TestOutcome, HarnessError> {
    let dirty = ctx.fixtures.read_bytes("m5/journal_crash_recovery.json")?;
    let bak = journal.with_file_name("journal.json.bak");
    ProbeRunner::write_bytes_atomic(journal, b"{corrupt-primary-journal")?;
    ProbeRunner::write_bytes_atomic(&bak, &dirty)?;
    let env = sandbox_temp_env(ctx, Some(journal));
    let out = ProbeRunner::run_cli(
        staged_exe,
        &["--restore-defaults", "--journal", j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--restore-defaults failed: {}", out.stderr),
        });
    }
    let healed: Value = ProbeRunner::read_json(journal)?;
    let parent = journal
        .parent()
        .ok_or_else(|| HarnessError::Probe("missing journal parent".to_owned()))?;
    let has_corrupt = fs::read_dir(parent)
        .map_err(|e| HarnessError::Probe(format!("read_dir: {e}")))?
        .flatten()
        .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
    if healed.get("clean_exit").and_then(Value::as_bool) != Some(true) || !has_corrupt {
        return Ok(TestOutcome::Failed {
            reason: "corrupt primary not quarantined or journal not healed cleanly".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "--guard recovered in {guard_ms}ms and --restore-defaults quarantined corrupt primary"
        ),
    })
}

fn t3_05_compliance_wcag_and_rtl(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = crate::helpers::check_gate(
        ctx,
        &["m5/a11y_workload_matrix.json"],
        PhaseTarget::Phase0,
        "Phase 0 compliance gate",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let out = run_xtask(ctx, &root, &["lint-deps"])?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("xtask lint-deps failed: {}", out.stderr),
        });
    }
    verify_repo_compliance_and_locale(&root)?;
    let matrix: Value =
        ProbeRunner::read_json(&ctx.fixtures.resolve("m5/a11y_workload_matrix.json")?)?;
    verify_wcag_and_motion_rtl(&root, &matrix)?;
    Ok(TestOutcome::Passed {
        detail:
            "lint-deps, zero emojis/WinEvent, WCAG AA >=4.5:1, motion <=400ms, and RTL verified"
                .to_owned(),
    })
}

fn verify_repo_compliance_and_locale(root: &Path) -> Result<(), HarnessError> {
    let cargo = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| HarnessError::Probe(format!("read Cargo.toml: {e}")))?;
    let toml_val = ProbeRunner::parse_toml_value(&cargo)?;
    let meta = toml_val
        .get("workspace")
        .and_then(|w| w.get("metadata"))
        .and_then(|m| m.get("deskr"))
        .ok_or_else(|| HarnessError::Probe("missing workspace.metadata.deskr".to_owned()))?;
    if !cargo.contains("MIT OR Apache-2.0")
        || meta.get("default_locale").and_then(|v| v.as_str()) != Some("en")
        || meta.get("first_translation").and_then(|v| v.as_str()) != Some("ar")
    {
        return Err(HarnessError::Probe(
            "root Cargo.toml missing MIT OR Apache-2.0 or en/ar locale metadata".to_owned(),
        ));
    }
    let banned = ["WINEVENT", "INCONTEXT"].join("_");
    for dir in [root.join("crates"), root.join("docs")] {
        let mut files = Vec::new();
        collect_files(&dir, &mut files)?;
        for file in files {
            let text = fs::read_to_string(&file)
                .map_err(|e| HarnessError::Probe(format!("read '{}': {e}", file.display())))?;
            if text.chars().any(is_emoji_codepoint) || text.contains(&banned) {
                return Err(HarnessError::Probe(format!(
                    "compliance violation (emoji or banned WinEvent) in '{}'",
                    file.display()
                )));
            }
        }
    }
    let watcher = fs::read_to_string(root.join("crates/platform-windows/src/shell_watcher.rs"))
        .map_err(|e| HarnessError::Probe(format!("read shell_watcher.rs: {e}")))?;
    if !watcher.contains("WINEVENT_OUTOFCONTEXT") {
        return Err(HarnessError::Probe(
            "shell_watcher.rs missing WINEVENT_OUTOFCONTEXT".to_owned(),
        ));
    }
    Ok(())
}

fn verify_wcag_and_motion_rtl(root: &Path, matrix: &Value) -> Result<(), HarnessError> {
    let pairs = matrix
        .get("contrast_pairs")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            HarnessError::Fixture("a11y_workload_matrix missing contrast_pairs".into())
        })?;
    for pair in pairs {
        let fg = parse_rgb(pair, "fg")?;
        let bg = parse_rgb(pair, "bg")?;
        let min_ratio = pair.get("min_ratio").and_then(Value::as_f64).unwrap_or(4.5);
        if wcag_contrast_ratio(fg, bg) < min_ratio {
            return Err(HarnessError::Probe(
                "WCAG contrast ratio < 4.5:1".to_owned(),
            ));
        }
    }
    let motion = fs::read_to_string(root.join("crates/core/src/motion.rs"))
        .map_err(|e| HarnessError::Probe(format!("read motion.rs: {e}")))?;
    let ui_text = fs::read_to_string(root.join("crates/ui-kit/src/text.rs"))
        .map_err(|e| HarnessError::Probe(format!("read ui-kit/text.rs: {e}")))?;
    let d2d_text = fs::read_to_string(root.join("crates/render-d2d/src/text.rs"))
        .map_err(|e| HarnessError::Probe(format!("read render-d2d/text.rs: {e}")))?;
    if !motion.contains("MAX_TRANSITION_MS: u16 = 400")
        || !motion.contains("transition_ms: 180")
        || !ui_text.contains("contains_rtl_script")
        || !d2d_text.contains("DWRITE_READING_DIRECTION_RIGHT_TO_LEFT")
        || !d2d_text.contains("SetLocaleName")
    {
        return Err(HarnessError::Probe(
            "motion.rs 400ms cap or DirectWrite RTL wiring check failed".to_owned(),
        ));
    }
    Ok(())
}

fn parse_rgb(entry: &Value, key: &str) -> Result<[u8; 3], HarnessError> {
    let arr = entry
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| HarnessError::Fixture(format!("missing rgb array '{key}'")))?;
    if arr.len() != 3 {
        return Err(HarnessError::Fixture(format!("{key} must have 3 channels")));
    }
    Ok([
        u8::try_from(arr[0].as_u64().unwrap_or(0)).unwrap_or(0),
        u8::try_from(arr[1].as_u64().unwrap_or(0)).unwrap_or(0),
        u8::try_from(arr[2].as_u64().unwrap_or(0)).unwrap_or(0),
    ])
}
