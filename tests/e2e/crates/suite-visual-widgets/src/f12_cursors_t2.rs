//! F12: Custom Cursors & Transactional Restore (Tier 2 boundary/negative tests).

use std::fs;
use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f12_cursors::stage_synthetic_cursor_pack_dir;
use crate::helpers::{
    OsRegistrySnapshot, SandboxSession, build_cursor_svg_manifest_json, count_quarantined_files,
};
use crate::synth::build_corrupt_ani_overflow;

/// Registers `F12` Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F12-T2-01",
        title: "Malformed .cur and integer-overflow .ani RIFF rejected safely without crash",
        feature: FeatureId::F12,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/cursor_pack_valid.toml"],
        run: f12_t2_01_malformed_cur_ani_rejected,
    },
    TestCase {
        id: "F12-T2-02",
        title: "Malformed SVG and SVG with external file:// URI rejected by --worker",
        feature: FeatureId::F12,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/cursor_invalid.svg"],
        run: f12_t2_02_worker_rejects_malformed_svg,
    },
    TestCase {
        id: "F12-T2-03",
        title: "Unknown cursor role and traversal asset path abort ImportCursorPack atomically",
        feature: FeatureId::F12,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/cursor_pack_invalid.toml"],
        run: f12_t2_03_unknown_role_atomic_abort,
    },
    TestCase {
        id: "F12-T2-04",
        title: "Out-of-bounds cursor size_px (<24 or >128) rejected on hot-reload",
        feature: FeatureId::F12,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/cursor_pack_invalid.toml"],
        run: f12_t2_04_scale_hotspot_bounds,
    },
    TestCase {
        id: "F12-T2-05",
        title: "Corrupt primary journal recovers cursor snapshot from .bak during --restore-defaults",
        feature: FeatureId::F12,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ConfigFile],
        fixture_deps: &[
            "m3/cursor_journal_corrupt.json",
            "m3/cursor_journal_dirty.json",
        ],
        run: f12_t2_05_corrupt_journal_bak_restore,
    },
    TestCase {
        id: "F12-T2-06",
        title: "Subsequent --host launch self-heals dirty cursor journal before fresh session",
        feature: FeatureId::F12,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m3/cursor_journal_dirty.json"],
        run: f12_t2_06_startup_self_heal_cursor_journal,
    },
];

fn f12_t2_01_malformed_cur_ani_rejected(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "memory-safe .cur/.ani parser ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let pack_dir = stage_synthetic_cursor_pack_dir(ctx, "corrupt_cur_pack")?;
    ProbeRunner::write_bytes_atomic(&pack_dir.join("arrow.cur"), &[0x00, 0x00, 0x02, 0x00])?;
    ProbeRunner::write_bytes_atomic(&pack_dir.join("wait.cur"), &build_corrupt_ani_overflow())?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "ImportCursorPack": { "path": pack_dir.to_string_lossy() }
    }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if reply.pointer("/Error/code") != Some(&json!("Validation"))
        || pong != json!("Pong")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("corrupt .cur/.ani pack was not rejected cleanly: {reply}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "truncated .cur and integer-overflow .ani RIFF rejected with Validation".to_owned(),
    })
}

fn f12_t2_02_worker_rejects_malformed_svg(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "SVG security rejection ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let session = SandboxSession::stage_portable(ctx)?;
    let bad_svg = session.stage_fixture(ctx, "m3/cursor_invalid.svg", "cursors/bad.svg")?;
    let out_cur = session.data_dir.join("cursors_bad_out/bad.cur");
    let manifest = session.write_data(
        "cursors/bad_svg_job.json",
        build_cursor_svg_manifest_json(&bad_svg, &out_cur).as_bytes(),
    )?;

    let job = format!("cursor-svg:{}", manifest.display());
    let out = session.run_cli(&["--worker", "--job", &job])?;
    if out.is_success() || out_cur.exists() {
        return Ok(TestOutcome::Failed {
            reason: "--worker unexpectedly accepted malformed/external-URI SVG".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "malformed/external-URI SVG failed --worker non-zero with zero outputs".to_owned(),
    })
}

fn f12_t2_03_unknown_role_atomic_abort(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "cursor pack validation ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let bad_dir = ctx.sandbox.root().join("bad_role_pack");
    fs::create_dir_all(&bad_dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    let raw = ctx.fixtures.read_bytes("m3/cursor_pack_invalid.toml")?;
    ProbeRunner::write_bytes_atomic(&bad_dir.join("pack.toml"), &raw)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "ImportCursorPack": { "path": bad_dir.to_string_lossy() }
    }))?;
    let status = session.pipe.request_json(json!("GetCursorStatus"))?;
    let exit = session.shutdown()?;
    if reply.pointer("/Error/code") != Some(&json!("Validation"))
        || status.pointer("/CursorStatus/enabled") != Some(&json!(false))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("invalid pack was not aborted atomically: {reply} / {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "unknown cursor role and traversal filename aborted atomically".to_owned(),
    })
}

fn f12_t2_04_scale_hotspot_bounds(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "cursor size bounds ship in Phase 2")
    {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/cursor_pack_invalid.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    ProbeRunner::write_bytes_atomic(
        &session.data_dir.join("config.toml"),
        b"schema_version = 1\n[cursors]\nsize_px = 512\n",
    )?;
    let reload = session.pipe.request_json(json!("ReloadConfig"))?;
    let status = session.pipe.request_json(json!("GetCursorStatus"))?;
    let exit = session.shutdown()?;
    if reload.pointer("/Error/code") != Some(&json!("Validation"))
        || status.pointer("/CursorStatus/size_px") != Some(&json!(32))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "expected size_px=512 Validation + preserved 32px: {reload} / {status}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "out-of-bounds cursor size_px=512 rejected while preserving 32px LKG".to_owned(),
    })
}

fn f12_t2_05_corrupt_journal_bak_restore(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "cursor .bak recovery ships in Phase 2")
    {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let session = SandboxSession::stage_portable(ctx)?;
    let bak_path = session.journal.with_extension("json.bak");
    ProbeRunner::write_bytes_atomic(
        &session.journal,
        &ctx.fixtures.read_bytes("m3/cursor_journal_corrupt.json")?,
    )?;
    ProbeRunner::write_bytes_atomic(
        &bak_path,
        &ctx.fixtures.read_bytes("m3/cursor_journal_dirty.json")?,
    )?;

    let j_str = session.journal.to_string_lossy().into_owned();
    let out = session.run_cli(&["--restore-defaults", "--journal", &j_str])?;
    let healed: Value = ProbeRunner::read_json(&session.journal)?;
    let cleared = healed.pointer("/cursors/modified_by_deskr") == Some(&json!(false));
    let clean = healed.get("clean_exit") == Some(&json!(true));
    if !out.is_success()
        || count_quarantined_files(&session.journal)? < 1
        || !cleared
        || !clean
        || OsRegistrySnapshot::capture()? != baseline
    {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "corrupt primary .bak restore failed: out={} healed={healed}",
                out.stderr
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "corrupt primary quarantined and cursor snapshot recovered from .bak".to_owned(),
    })
}

fn f12_t2_06_startup_self_heal_cursor_journal(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "startup_self_heal for cursors ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let dirty = ctx.fixtures.read_bytes("m3/cursor_journal_dirty.json")?;
    let journal_path = ctx.sandbox.portable_journal_path();
    ProbeRunner::write_bytes_atomic(&journal_path, &dirty)?;

    let mut session = LiveHostSession::launch(ctx, Some(b"schema_version = 1\n"), &[])?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let crash_count = status
        .pointer("/HostStatus/recent_crash_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let journal_file = session.data_dir.join("journal.json");
    let exit = session.shutdown()?;
    std::thread::sleep(Duration::from_millis(50));
    let after: Value = ProbeRunner::read_json(&journal_file)?;
    if crash_count < 1 || after.get("clean_exit") != Some(&json!(true)) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("startup_self_heal mismatch: status={status} after={after}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--host startup_self_heal recovered dirty cursor journal and closed cleanly"
            .to_owned(),
    })
}
