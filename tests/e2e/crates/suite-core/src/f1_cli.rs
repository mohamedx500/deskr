//! F1: CLI & 4-Mode Process Model (Tier 1 tests).

use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, HostChildGuard, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner,
    SuiteRegistry, TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::json;

use crate::f1_cli_t2;
use crate::host_probe;

const CLI_TIMEOUT: Duration = Duration::from_secs(10);

pub fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f1_cli_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F1-T1-01",
        title: "Help banner matches across no-args, --help, and -h",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t1_01_help_banner,
    },
    TestCase {
        id: "F1-T1-02",
        title: "Version flags --version and -V report deskr semver",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t1_02_version_flag,
    },
    TestCase {
        id: "F1-T1-03",
        title: "Host mode --host runs cleanly in isolated portable sandbox",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m1/journal_clean.json"],
        run: f1_t1_03_host_mode,
    },
    TestCase {
        id: "F1-T1-04",
        title: "Host --dry-run, --worker noop, and idle --shutdown exit zero cleanly",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t1_04_modes_exit_zero,
    },
    TestCase {
        id: "F1-T1-05",
        title: "Single-instance mutex and versioned per-user named-pipe IPC",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &[],
        run: f1_t1_05_mutex_and_ipc,
    },
    TestCase {
        id: "F1-T1-06",
        title: "CLI --shutdown stops resident --host cleanly over per-user IPC",
        feature: FeatureId::F1,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[
            ProbeMode::Cli,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &[],
        run: f1_t1_06_shutdown_cli_live,
    },
];

pub(crate) fn run_isolated(
    ctx: &TestContext<'_>,
    args: &[&str],
) -> Result<deskr_e2e_harness::CliOutput, HarnessError> {
    let exe = ctx.target.exe_path()?;
    let j = ctx.sandbox.journal_path();
    let env = ctx.sandbox.child_env_pairs(Some(&j));
    ProbeRunner::run_cli(exe, args, &env, None, CLI_TIMEOUT)
}

fn f1_t1_01_help_banner(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let none = run_isolated(ctx, &[])?;
    let long = run_isolated(ctx, &["--help"])?;
    let short = run_isolated(ctx, &["-h"])?;
    if !none.is_success() || !long.is_success() || !short.is_success() {
        return Ok(TestOutcome::Failed {
            reason: "help invocation exited non-zero".to_owned(),
        });
    }
    if none.stdout != long.stdout || long.stdout != short.stdout {
        return Ok(TestOutcome::Failed {
            reason: "help output differed across no-args/--help/-h".to_owned(),
        });
    }
    for token in [
        "deskr",
        "--host",
        "--center",
        "--guard",
        "--worker",
        "--restore-defaults",
        "--shutdown",
        "--version",
    ] {
        if !long.stdout.contains(token) {
            return Ok(TestOutcome::Failed {
                reason: format!("help output missing '{token}'"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "no-args, --help, and -h produced identical v1.0 4-mode banner".to_owned(),
    })
}

fn f1_t1_02_version_flag(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    for flag in ["--version", "-V"] {
        let out = run_isolated(ctx, &[flag])?;
        if !out.is_success() || !out.stderr.is_empty() {
            return Ok(TestOutcome::Failed {
                reason: format!("{flag} failed or emitted stderr: {}", out.stderr),
            });
        }
        let trimmed = out.stdout.trim();
        let Some(ver) = trimmed.strip_prefix("deskr ") else {
            return Ok(TestOutcome::Failed {
                reason: format!("{flag} output '{trimmed}' missing 'deskr ' prefix"),
            });
        };
        if ver.split('.').count() != 3 {
            return Ok(TestOutcome::Failed {
                reason: format!("{flag} version '{ver}' is not semver"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "--version and -V emitted valid deskr semver".to_owned(),
    })
}

fn f1_t1_03_host_mode(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let clean = ctx.fixtures.read_bytes("m1/journal_clean.json")?;
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    ctx.sandbox.enable_portable_flag()?;
    let journal = ctx.sandbox.portable_journal_path();
    ProbeRunner::write_bytes_atomic(&journal, &clean)?;
    let env = host_probe::sandbox_temp_env(ctx, None);
    let res =
        host_probe::run_host_dual_mode(&staged_exe, &env, ctx.target.active_phase(), CLI_TIMEOUT)?;
    if ctx.sandbox.local_appdata_dir().join("deskr").exists() {
        return Ok(TestOutcome::Failed {
            reason: "--host touched LOCALAPPDATA\\deskr despite portable.flag".to_owned(),
        });
    }
    let after: serde_json::Value = ProbeRunner::read_json(&journal)?;
    if after.get("clean_exit").and_then(serde_json::Value::as_bool) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: "--host did not leave portable journal clean_exit=true".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "--host exited cleanly in isolated portable sandbox ({:?})",
            res.mode
        ),
    })
}

fn f1_t1_04_modes_exit_zero(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let staged_exe = ctx.sandbox.stage_binary(ctx.target.exe_path()?)?;
    ctx.sandbox.enable_portable_flag()?;
    let env = ctx.sandbox.child_env_pairs(None);
    let cases: &[&[&str]] = &[
        &["--host", "--dry-run"],
        &["--worker", "--job", "noop"],
        &["--shutdown"],
    ];
    for args in cases {
        let out = ProbeRunner::run_cli(&staged_exe, args, &env, None, CLI_TIMEOUT)?;
        if !out.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("args {args:?} exited {:?}: {}", out.exit_code, out.stderr),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "--host --dry-run, --worker noop, and idle --shutdown exited 0".to_owned(),
    })
}

fn f1_t1_05_mutex_and_ipc(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "single-instance mutex & named pipe server ship in Phase 1",
    ) {
        return Ok(skip);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let primary_pid = session.child.pid().unwrap_or(0);
    let env = ctx.sandbox.child_env_pairs(None);
    let dup = ProbeRunner::run_cli(&session.staged_exe, &["--host"], &env, None, CLI_TIMEOUT)?;
    if !dup.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("duplicate --host exited non-zero: {:?}", dup.exit_code),
        });
    }
    let status_resp = session.pipe.request_json(json!("GetHostStatus"))?;
    let reported_pid = status_resp
        .pointer("/HostStatus/host_pid")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let exit = session.shutdown()?;
    if !exit.success() || reported_pid != u64::from(primary_pid) {
        return Ok(TestOutcome::Failed {
            reason: format!("primary_pid={primary_pid}, reported_pid={reported_pid}, exit={exit}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("duplicate --host exited 0; primary PID {primary_pid} stayed active"),
    })
}

fn f1_t1_06_shutdown_cli_live(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase1, "--shutdown IPC CLI ships in Phase 1")
    {
        return Ok(skip);
    }
    let session = LiveHostSession::launch(ctx, None, &[])?;
    let staged_exe = session.staged_exe.clone();
    let journal = session.data_dir.join("journal.json");
    let mut child: HostChildGuard = session.child;
    drop(session.pipe);

    let env = ctx.sandbox.child_env_pairs(None);
    let out = ProbeRunner::run_cli(&staged_exe, &["--shutdown"], &env, None, CLI_TIMEOUT)?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--shutdown CLI failed: {}", out.stderr),
        });
    }
    let Some(exit) = child.wait_timeout(Duration::from_secs(4))? else {
        return Ok(TestOutcome::Failed {
            reason: "--host did not terminate within 4s of --shutdown CLI".to_owned(),
        });
    };
    let after: serde_json::Value = ProbeRunner::read_json(&journal)?;
    if !exit.success() || after.get("clean_exit").and_then(|v| v.as_bool()) != Some(true) {
        return Ok(TestOutcome::Failed {
            reason: format!("exit={exit}, journal={after}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--shutdown CLI stopped resident --host cleanly with clean_exit=true".to_owned(),
    })
}
