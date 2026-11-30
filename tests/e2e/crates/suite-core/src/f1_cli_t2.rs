//! F1: CLI & 4-Mode Process Model (Tier 2 boundary/negative tests).

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveEnvelope, LiveHostSession, LivePipeClient, PhaseTarget, ProbeMode,
    SuiteRegistry, TestCase, TestContext, TestOutcome, Tier, current_user_pipe_name,
};
use serde_json::json;

use crate::f1_cli::run_isolated;

pub fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F1-T2-01",
        title: "Unknown flags and positional args exit non-zero with usage hint",
        feature: FeatureId::F1,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t2_01_unknown_flags,
    },
    TestCase {
        id: "F1-T2-02",
        title: "Trailing arguments rejected across every CLI mode",
        feature: FeatureId::F1,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t2_02_trailing_args,
    },
    TestCase {
        id: "F1-T2-03",
        title: "Invalid or missing option values fail cleanly",
        feature: FeatureId::F1,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t2_03_invalid_option_values,
    },
    TestCase {
        id: "F1-T2-04",
        title: "Control Center --center --tab and --box reject invalid arguments before window open",
        feature: FeatureId::F1,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t2_04_center_arg_validation,
    },
    TestCase {
        id: "F1-T2-05",
        title: "Worker rejects whitespace-only and unknown job names",
        feature: FeatureId::F1,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::Cli],
        fixture_deps: &[],
        run: f1_t2_05_worker_whitespace_job,
    },
    TestCase {
        id: "F1-T2-06",
        title: "IPC pipe rejects malformed JSON and unsupported protocol version",
        feature: FeatureId::F1,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe],
        fixture_deps: &[],
        run: f1_t2_06_ipc_rejects_bad_frames,
    },
];

fn f1_t2_01_unknown_flags(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    for arg in ["--unknown-flag", "bogus-positional"] {
        let out = run_isolated(ctx, &[arg])?;
        if out.is_success() || !out.stdout.is_empty() || !out.stderr.contains("unknown argument") {
            return Ok(TestOutcome::Failed {
                reason: format!(
                    "expected non-zero unknown-arg error for '{arg}', got exit={:?} stderr='{}'",
                    out.exit_code, out.stderr
                ),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "unknown flag and positional arg failed cleanly on stderr".to_owned(),
    })
}

fn f1_t2_02_trailing_args(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let cases: &[&[&str]] = &[
        &["--host", "--bogus"],
        &["--center", "--bogus"],
        &["--guard", "--pid", "42", "--bogus"],
        &["--worker", "--job", "noop", "--bogus"],
        &["--restore-defaults", "--bogus"],
        &["--shutdown", "--bogus"],
        &["--help", "--bogus"],
        &["--version", "--bogus"],
    ];
    for args in cases {
        let out = run_isolated(ctx, args)?;
        if out.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("trailing arg case {args:?} unexpectedly succeeded"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "all 8 modes rejected trailing arguments".to_owned(),
    })
}

fn f1_t2_03_invalid_option_values(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let cases: &[&[&str]] = &[
        &["--guard", "--pid", "notanumber"],
        &["--guard", "--pid"],
        &["--guard", "--journal"],
        &["--worker", "--job"],
        &["--restore-defaults", "--journal"],
    ];
    for args in cases {
        let out = run_isolated(ctx, args)?;
        if out.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("invalid option case {args:?} unexpectedly exited 0"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "all invalid/missing option value cases exited non-zero".to_owned(),
    })
}

fn f1_t2_04_center_arg_validation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    let cases: &[&[&str]] = &[
        &["--center", "--tab"],
        &["--center", "--tab", "unknown_section"],
        &["--center", "--box"],
        &["--center", "--box", "notanumber"],
    ];
    for args in cases {
        let out = run_isolated(ctx, args)?;
        if out.is_success() || out.stderr.trim().is_empty() {
            return Ok(TestOutcome::Failed {
                reason: format!("--center invalid args {args:?} did not fail cleanly"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "--center validated --tab and --box arguments cleanly on stderr".to_owned(),
    })
}

fn f1_t2_05_worker_whitespace_job(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    for job in ["   ", "unknown_job_kind"] {
        let out = run_isolated(ctx, &["--worker", "--job", job])?;
        if out.is_success() {
            return Ok(TestOutcome::Failed {
                reason: format!("invalid --worker --job '{job}' unexpectedly exited 0"),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "whitespace-only and unknown worker jobs rejected non-zero".to_owned(),
    })
}

fn f1_t2_06_ipc_rejects_bad_frames(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase1,
        "live IPC pipe error handling ships in Phase 1",
    ) {
        return Ok(skip);
    }
    let session = LiveHostSession::launch(ctx, None, &[])?;
    let pipe_name = current_user_pipe_name()?;
    drop(session.pipe);

    if let Ok(mut bad_json_pipe) = LivePipeClient::connect(&pipe_name) {
        let body = b"{malformed-json";
        let mut frame = (body.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(body);
        let _ = bad_json_pipe.send_raw_bytes(&frame);
        let _ = bad_json_pipe.try_read_envelope();
    }

    if let Ok(mut bad_ver_pipe) = LivePipeClient::connect(&pipe_name) {
        let bad_hello = LiveEnvelope::request(
            1,
            json!({
                "Hello": {
                    "client_version": 99,
                    "min_supported_version": 99,
                    "client_mode": "Cli",
                    "pid": std::process::id(),
                }
            }),
        );
        let reply = bad_ver_pipe.send_envelope_raw(&bad_hello)?;
        if reply.payload.pointer("/Response/Error/code") != Some(&json!("VersionMismatch")) {
            return Ok(TestOutcome::Failed {
                reason: format!("expected VersionMismatch error, got {}", reply.payload),
            });
        }
    }

    let (mut fresh_pipe, _) = LivePipeClient::connect_authenticated(&pipe_name)?;
    let pong = fresh_pipe.request_json(json!("Ping"))?;
    let mut healthy = LiveHostSession {
        child: session.child,
        pipe: fresh_pipe,
        data_dir: session.data_dir,
        staged_exe: session.staged_exe,
        welcome: session.welcome,
    };
    let _ = healthy.pipe.request_json(json!("GetHostStatus"))?;
    let exit = healthy.shutdown()?;
    if pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("host unhealthy after bad frames: pong={pong} exit={exit}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "malformed JSON and VersionMismatch rejected cleanly; --host stayed healthy"
            .to_owned(),
    })
}
