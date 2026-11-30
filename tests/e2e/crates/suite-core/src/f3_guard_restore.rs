//! F3: Guard, R3 Restoration & Safe Mode (Tier 1 tests).
//!
//! All Phase 0 tests execute strictly against isolated `SandboxEnv` journals
//! without hiding or mutating live `WinSta0\Default` desktop icons.

use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f3_guard_restore_t2;
use crate::host_probe::{self, HostProbeMode};

const CLI_TIMEOUT: Duration = Duration::from_secs(10);

pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f3_guard_restore_t2::register(registry);
}

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn pid(&self) -> Option<u32> {
        self.0.as_ref().map(Child::id)
    }

    fn kill_and_wait(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_and_wait();
    }
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F3-T1-01",
        title: "Guard --pid waits for normal child exit and marks sandbox journal clean",
        feature: FeatureId::F3,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f3_t1_01_guard_normal_exit,
    },
    TestCase {
        id: "F3-T1-02",
        title: "Guard detects forced process termination and restores journal within <= 2s",
        feature: FeatureId::F3,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_dirty.json"],
        run: f3_t1_02_guard_forced_kill_recovery,
    },
    TestCase {
        id: "F3-T1-03",
        title: "Host startup_self_heal recovers dirty sandbox journal without touching desktop",
        feature: FeatureId::F3,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &[],
        run: f3_t1_03_host_startup_self_heal,
    },
    TestCase {
        id: "F3-T1-04",
        title: "CLI --restore-defaults heals sandbox journal safely and prints status",
        feature: FeatureId::F3,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ConfigFile],
        fixture_deps: &[],
        run: f3_t1_04_restore_defaults_cli,
    },
    TestCase {
        id: "F3-T1-05",
        title: "Guard recovers dirty journal from .bak when primary is corrupt",
        feature: FeatureId::F3,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m1/journal_corrupt.json"],
        run: f3_t1_05_guard_bak_recovery,
    },
    TestCase {
        id: "F3-T1-06",
        title: "Rotating local logs and redacted diagnostic bundle",
        feature: FeatureId::F3,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::ProcessLifecycle],
        fixture_deps: &[],
        run: f3_t1_06_rotating_logs_diagnostics,
    },
];

pub(crate) fn safe_dirty_snapshot_journal(host_pid: u32) -> Vec<u8> {
    let val = json!({
        "schema_version": 1,
        "session_id": 9001,
        "host_pid": host_pid,
        "started_at_epoch_secs": 1732400200,
        "clean_exit": false,
        "desktop_icons": {
            "original_registry_hide_icons": 0,
            "original_f_hide_icons": false,
            "original_defview_visible": false,
            "original_listview_visible": false,
            "mechanism": "None",
            "modified_by_deskr": true
        }
    });
    serde_json::to_vec_pretty(&val).unwrap_or_default()
}

fn f3_t1_01_guard_normal_exit(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    ProbeRunner::write_bytes_atomic(&journal, &ctx.fixtures.read_bytes("m1/journal_dirty.json")?)?;

    let child = ProbeRunner::spawn_child(ctx.target.exe_path()?, &["--version"], &[])?;
    let pid_str = child.id().to_string();
    let j_str = journal.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let guard_out = ProbeRunner::run_cli(
        ctx.target.exe_path()?,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !guard_out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--guard --pid failed: {}", guard_out.stderr),
        });
    }
    let after: Value = ProbeRunner::read_json(&journal)?;
    if after.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "journal clean_exit not marked true after waited child exited".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--guard waited on child PID and marked sandbox journal clean".to_owned(),
    })
}

fn f3_t1_02_guard_forced_kill_recovery(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let sleeper = if cfg!(windows) {
        Command::new("ping")
            .args(["-n", "15", "127.0.0.1"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    } else {
        Command::new("sleep")
            .arg("15")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    }
    .map_err(|e| HarnessError::Probe(format!("failed to spawn sleeper: {e}")))?;
    let mut sleeper_guard = ChildGuard(Some(sleeper));
    let pid = sleeper_guard
        .pid()
        .ok_or_else(|| HarnessError::Probe("missing sleeper PID".to_owned()))?;
    ProbeRunner::write_bytes_atomic(&journal, &ctx.fixtures.read_bytes("m1/journal_dirty.json")?)?;

    let pid_str = pid.to_string();
    let j_str = journal.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let mut guard_proc = ProbeRunner::spawn_child(
        ctx.target.exe_path()?,
        &["--guard", "--pid", &pid_str, "--journal", &j_str],
        &env,
    )?;
    thread::sleep(Duration::from_millis(150));
    if matches!(guard_proc.try_wait(), Ok(Some(_))) {
        return Ok(TestOutcome::Failed {
            reason: "--guard exited prematurely before target process was killed".to_owned(),
        });
    }
    let start = Instant::now();
    sleeper_guard.kill_and_wait();
    let status = wait_guard_exit(&mut guard_proc, Duration::from_secs(2))?;
    if !status.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--guard exited with {status} after forced kill"),
        });
    }
    let after: Value = ProbeRunner::read_json(&journal)?;
    if after.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "--guard did not mark clean_exit=true after forced kill".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "--guard recovered within {} ms after TerminateProcess",
            start.elapsed().as_millis()
        ),
    })
}

fn wait_guard_exit(
    guard: &mut Child,
    timeout: Duration,
) -> Result<std::process::ExitStatus, HarnessError> {
    let deadline = Instant::now() + timeout;
    loop {
        match guard.try_wait() {
            Ok(Some(s)) => return Ok(s),
            Ok(None) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = guard.kill();
                let _ = guard.wait();
                return Err(HarnessError::Probe(
                    "--guard exceeded 2000 ms recovery budget".to_owned(),
                ));
            }
            Err(e) => return Err(HarnessError::Probe(format!("try_wait guard: {e}"))),
        }
    }
}

fn f3_t1_03_host_startup_self_heal(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    ctx.sandbox.enable_portable_flag()?;
    let journal = ctx.sandbox.portable_journal_path();
    ProbeRunner::write_bytes_atomic(&journal, &safe_dirty_snapshot_journal(77777))?;
    let env = host_probe::sandbox_temp_env(ctx, Some(&journal));
    let res =
        host_probe::run_host_dual_mode(&staged_exe, &env, ctx.target.active_phase(), CLI_TIMEOUT)?;
    let healed: Value = ProbeRunner::read_json(&journal)?;
    if healed.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "--host startup_self_heal did not mark dirty journal clean".to_owned(),
        });
    }
    if ctx.sandbox.local_appdata_dir().join("deskr").exists() {
        return Ok(TestOutcome::Failed {
            reason: "--host touched LOCALAPPDATA\\deskr in portable mode".to_owned(),
        });
    }
    if res.mode == HostProbeMode::IpcShutdown {
        ProbeRunner::write_bytes_atomic(&journal, &safe_dirty_snapshot_journal(77778))?;
        let dry = ProbeRunner::run_cli(
            &staged_exe,
            &["--host", "--dry-run"],
            &env,
            None,
            CLI_TIMEOUT,
        )?;
        if !dry.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("--host --dry-run self-heal failed: {}", dry.stderr),
            });
        }
        let dry_healed: Value = ProbeRunner::read_json(&journal)?;
        if dry_healed.get("clean_exit").and_then(Value::as_bool) != Some(true) {
            return Ok(TestOutcome::Failed {
                reason: "--host --dry-run did not mark dirty journal clean".to_owned(),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "--host startup_self_heal recovered dirty sandbox journal".to_owned(),
    })
}

fn f3_t1_04_restore_defaults_cli(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    ProbeRunner::write_bytes_atomic(&journal, &safe_dirty_snapshot_journal(88888))?;
    let j_str = journal.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal));
    let out = ProbeRunner::run_cli(
        ctx.target.exe_path()?,
        &["--restore-defaults", "--journal", &j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if !out.is_success() || !out.stdout.contains("restored Windows defaults") {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "--restore-defaults failed (exit={:?}): stdout='{}' stderr='{}'",
                out.exit_code, out.stdout, out.stderr
            ),
        });
    }
    let healed: Value = ProbeRunner::read_json(&journal)?;
    if healed.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "--restore-defaults did not mark journal clean_exit=true".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--restore-defaults healed sandbox journal safely".to_owned(),
    })
}

fn f3_t1_05_guard_bak_recovery(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let journal = ctx.sandbox.portable_journal_path();
    let bak = journal.with_file_name("journal.json.bak");
    ProbeRunner::write_bytes_atomic(
        &journal,
        &ctx.fixtures.read_bytes("m1/journal_corrupt.json")?,
    )?;
    ProbeRunner::write_bytes_atomic(&bak, &safe_dirty_snapshot_journal(99999))?;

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
            reason: format!("--guard .bak recovery failed: {}", out.stderr),
        });
    }
    let healed: Value = ProbeRunner::read_json(&journal)?;
    if healed.get("clean_exit").and_then(Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "--guard did not mark .bak-recovered journal clean".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--guard recovered dirty .bak snapshot and healed primary".to_owned(),
    })
}

fn f3_t1_06_rotating_logs_diagnostics(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "rotating logs & diagnostic report ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let cfg = b"schema_version = 1\n[logging]\nlevel = \"info\"\nmax_log_files = 3\nmax_log_bytes = 65536\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let report = session.pipe.request_json(json!("GetDiagnosticReport"))?;
    let text = report
        .pointer("/DiagnosticReport/text")
        .and_then(Value::as_str)
        .unwrap_or("");
    let raw_profile = ctx.sandbox.userprofile_dir().to_string_lossy().into_owned();
    let log_file = session.data_dir.join("logs").join("deskr.log");
    let has_log = log_file.is_file();
    let scrubbed = !text.is_empty() && text.contains("deskr") && !text.contains(&raw_profile);
    let exit = session.shutdown()?;
    if !has_log || !scrubbed || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "has_log={has_log}, scrubbed={scrubbed}, report_len={}",
                text.len()
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "logs/deskr.log created and GetDiagnosticReport scrubbed USERPROFILE".to_owned(),
    })
}
