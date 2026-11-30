//! Tier 5 adversarial and security tests `T5-01`..`T5-05` (`M-Final`).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveEnvelope, LiveHostSession, LivePipeClient, MAX_FRAME_BYTES,
    PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry, TestCase, TestContext, TestOutcome, Tier,
    current_user_pipe_name,
};
use serde_json::json;

use crate::helpers::{CLI_TIMEOUT, check_gate, sandbox_temp_env, stage_portable_exe};
use crate::ipc_client::build_stored_zip;

/// Registers Tier 5 adversarial cases `T5-01`..`T5-05`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T5-01",
        title: "Oversized >1 MiB IPC frame header rejected without crashing or wedging --host",
        feature: FeatureId::F1,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m5/portable_dev_config.toml"],
        run: t5_01_oversized_ipc_frame,
    },
    TestCase {
        id: "T5-02",
        title: "Truncated IPC header and mid-frame EOF handled cleanly without hanging --host",
        feature: FeatureId::F1,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m5/portable_dev_config.toml"],
        run: t5_02_truncated_ipc_eof,
    },
    TestCase {
        id: "T5-03",
        title: "Unauthenticated ListBoxes/Shutdown before Hello handshake rejected safely",
        feature: FeatureId::F1,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase1,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m5/portable_dev_config.toml"],
        run: t5_03_unauthenticated_before_hello,
    },
    TestCase {
        id: "T5-04",
        title: "Malicious .deskrtheme zip-slip ('../../') and u32::MAX zip-bomb rejected cleanly",
        feature: FeatureId::F13,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m5/theme_cursor_wallpaper_bundle.toml"],
        run: t5_04_zip_slip_and_zip_bomb,
    },
    TestCase {
        id: "T5-05",
        title: "Integer-overflow .ani RIFF and external file:// entity SVG cursor rejected safely",
        feature: FeatureId::F12,
        tier: Tier::Tier5Adversarial,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::Cli],
        fixture_deps: &["m5/cursor_cross_arrow.svg"],
        run: t5_05_overflow_ani_and_xxe_svg,
    },
];

fn t5_01_oversized_ipc_frame(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/portable_dev_config.toml"],
        PhaseTarget::Phase1,
        "IPC frame cap ships in Phase 1",
    )? {
        return Ok(out);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let pipe_name = current_user_pipe_name()?;
    if let Ok(mut rogue) = LivePipeClient::connect(&pipe_name) {
        let over_len = MAX_FRAME_BYTES.saturating_add(4096);
        let _ = rogue.send_raw_bytes(&over_len.to_le_bytes());
    }
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--host unhealthy after >1MiB frame header: pong={pong}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "oversized >1 MiB IPC frame header rejected while --host stayed responsive"
            .to_owned(),
    })
}

fn t5_02_truncated_ipc_eof(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/portable_dev_config.toml"],
        PhaseTarget::Phase1,
        "IPC truncated EOF handling ships in Phase 1",
    )? {
        return Ok(out);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let pipe_name = current_user_pipe_name()?;
    if let Ok(mut half_hdr) = LivePipeClient::connect(&pipe_name) {
        let _ = half_hdr.send_raw_bytes(&[0x10, 0x00]);
    }
    if let Ok(mut half_body) = LivePipeClient::connect(&pipe_name) {
        let _ = half_body.send_raw_bytes(&[0x40, 0x00, 0x00, 0x00, b'{', b'"']);
    }
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--host hung or failed after truncated EOF: pong={pong}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "2-byte header EOF and mid-JSON EOF handled cleanly without wedging --host"
            .to_owned(),
    })
}

fn t5_03_unauthenticated_before_hello(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/portable_dev_config.toml"],
        PhaseTarget::Phase1,
        "Mandatory Hello handshake ships in Phase 1",
    )? {
        return Ok(out);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let pipe_name = current_user_pipe_name()?;
    let mut unauth_rejected = true;
    if let Ok(mut rogue) = LivePipeClient::connect(&pipe_name) {
        let env = LiveEnvelope::request(1, json!("Shutdown"));
        if let Ok(reply) = rogue.send_envelope_raw(&env)
            && reply.payload.pointer("/Response/Error").is_none()
        {
            unauth_rejected = false;
        }
    }
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if !unauth_rejected || pong != json!("Pong") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "unauth Shutdown was not rejected! rejected={unauth_rejected} pong={pong}"
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "unauthenticated pre-Hello Shutdown rejected while --host remained alive"
            .to_owned(),
    })
}

fn t5_04_zip_slip_and_zip_bomb(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/theme_cursor_wallpaper_bundle.toml"],
        PhaseTarget::Phase2,
        "Adversarial .deskrtheme guards ship in Phase 2",
    )? {
        return Ok(out);
    }
    let manifest = ctx
        .fixtures
        .read_bytes("m5/theme_cursor_wallpaper_bundle.toml")?;
    let slip = build_stored_zip(&[
        ("../../pwned_escape.txt", b"bad"),
        ("manifest.toml", &manifest),
    ]);
    let mut bomb = build_stored_zip(&[("manifest.toml", &manifest)]);
    if bomb.len() > 26 {
        bomb[22..26].copy_from_slice(&u32::MAX.to_le_bytes());
    }
    let slip_p = ctx.sandbox.root().join("t5_slip.deskrtheme");
    let bomb_p = ctx.sandbox.root().join("t5_bomb.deskrtheme");
    ProbeRunner::write_bytes_atomic(&slip_p, &slip)?;
    ProbeRunner::write_bytes_atomic(&bomb_p, &bomb)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let r1 = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": slip_p.to_string_lossy() }
    }))?;
    let r2 = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": bomb_p.to_string_lossy() }
    }))?;
    let escaped = ctx.sandbox.root().join("pwned_escape.txt").exists();
    let exit = session.shutdown()?;
    if r1.pointer("/Error/code") != Some(&json!("Validation"))
        || r2.pointer("/Error/code") != Some(&json!("Validation"))
        || escaped
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("r1={r1} r2={r2} escaped={escaped}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "zip-slip and u32::MAX zip-bomb rejected with zero escaped files".to_owned(),
    })
}

fn t5_05_overflow_ani_and_xxe_svg(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/cursor_cross_arrow.svg"],
        PhaseTarget::Phase2,
        "Adversarial cursor parser ships in Phase 2",
    )? {
        return Ok(out);
    }
    let _ = ctx.fixtures.read_bytes("m5/cursor_cross_arrow.svg")?;
    let mut overflow_ani = Vec::new();
    overflow_ani.extend_from_slice(b"RIFF\x20\x00\x00\x00ACONanih\x0c\x00\x00\x00");
    overflow_ani.extend_from_slice(&4u32.to_le_bytes());
    overflow_ani.extend_from_slice(&u32::MAX.to_le_bytes());
    overflow_ani.extend_from_slice(&u32::MAX.to_le_bytes());

    let bad_pack = ctx.sandbox.root().join("t5_ani_pack");
    fs::create_dir_all(&bad_pack).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&bad_pack.join("wait.ani"), &overflow_ani)?;
    ProbeRunner::write_bytes_atomic(
        &bad_pack.join("pack.toml"),
        b"schema_version = 1\nid = \"bad_ani\"\nname = \"Bad\"\nauthor = \"t5\"\nlicense = \"MIT\"\n[roles]\nwait = \"wait.ani\"\n",
    )?;

    let staged = stage_portable_exe(ctx)?;
    let env = sandbox_temp_env(ctx, None);
    let xxe_svg = ctx.sandbox.root().join("xxe.svg");
    let out_cur = ctx.sandbox.root().join("xxe.cur");
    let job = ctx.sandbox.root().join("xxe_job.json");
    ProbeRunner::write_bytes_atomic(
        &xxe_svg,
        b"<!DOCTYPE svg [<!ENTITY x SYSTEM \"file:///C:/Windows/win.ini\">]><svg viewBox=\"NaN NaN 0 0\"><image href=\"file:///C:/Windows/win.ini\"/></svg>",
    )?;
    ProbeRunner::write_bytes_atomic(
        &job,
        json!({
            "sizes_px": [32],
            "entries": [{ "svg_path": xxe_svg, "out_cur_path": out_cur, "hotspot_norm": [0.5, 0.5] }]
        })
        .to_string()
        .as_bytes(),
    )?;
    let cli = ProbeRunner::run_cli(
        &staged,
        &[
            "--worker",
            "--job",
            &format!("cursor-svg:{}", job.display()),
        ],
        &env,
        None,
        CLI_TIMEOUT,
    )?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let imp = session.pipe.request_json(json!({
        "ImportCursorPack": { "path": bad_pack.to_string_lossy() }
    }))?;
    let exit = session.shutdown()?;
    if cli.is_success()
        || out_cur.exists()
        || imp.pointer("/Error/code") != Some(&json!("Validation"))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("cli_ok={} imp={imp}", cli.is_success()),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "u32::MAX .ani RIFF and XXE/NaN SVG cursor rejected safely".to_owned(),
    })
}
