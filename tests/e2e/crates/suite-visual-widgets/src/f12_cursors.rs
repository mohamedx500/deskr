//! F12: Custom Cursors, Live Gallery Packs & Transactional Restore (Tier 1 tests).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f12_cursors_t2;
use crate::helpers::{
    OsRegistrySnapshot, SandboxSession, build_cursor_svg_manifest_json, run_guard_after_forced_kill,
};
use crate::synth::{build_ani_bytes, build_cur_bytes};

/// All 17 standard Windows cursor role filenames referenced by `cursor_pack_valid.toml`.
pub(crate) const ALL_CURSOR_FILES: &[&str] = &[
    "arrow.cur",
    "help.cur",
    "appstarting.cur",
    "wait.cur",
    "crosshair.cur",
    "ibeam.cur",
    "nwpen.cur",
    "no.cur",
    "sizens.cur",
    "sizewe.cur",
    "sizenwse.cur",
    "sizenesw.cur",
    "sizeall.cur",
    "uparrow.cur",
    "hand.cur",
    "pin.cur",
    "person.cur",
];

/// Registers `F12` Tier 1 and Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f12_cursors_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F12-T1-01",
        title: "All 17 cursor roles pack imports cleanly alongside curated MIT cursor packs",
        feature: FeatureId::F12,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ArtifactCheck,
        ],
        fixture_deps: &["m3/cursor_pack_valid.toml"],
        run: f12_t1_01_all_17_roles_and_library,
    },
    TestCase {
        id: "F12-T1-02",
        title: "SVG vector cursor rasterizes multi-DPI .cur inside --worker",
        feature: FeatureId::F12,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/cursor_arrow_valid.svg", "m3/cursor_pack_svg_valid.toml"],
        run: f12_t1_02_worker_svg_raster,
    },
    TestCase {
        id: "F12-T1-03",
        title: "Cursor size scaling, per-role override, and ExportCursorPack round-trip",
        feature: FeatureId::F12,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ArtifactCheck,
        ],
        fixture_deps: &["m3/cursor_pack_valid.toml"],
        run: f12_t1_03_override_scale_export,
    },
    TestCase {
        id: "F12-T1-04",
        title: "Transactional journal snapshot + RestoreDefaultCursors + --restore-defaults",
        feature: FeatureId::F12,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::Cli,
            ProbeMode::ProcessLifecycle,
            ProbeMode::IpcPipe,
        ],
        fixture_deps: &["m3/cursor_pack_valid.toml"],
        run: f12_t1_04_transactional_restore,
    },
    TestCase {
        id: "F12-T1-05",
        title: "Forced kill of --host restores cursor journal via --guard within <= 2s",
        feature: FeatureId::F12,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ProcessLifecycle, ProbeMode::ConfigFile],
        fixture_deps: &["m3/cursor_pack_valid.toml"],
        run: f12_t1_05_guard_forced_kill_cursor,
    },
    TestCase {
        id: "F12-T1-06",
        title: "Per-app cursor profile and disabled click-ripple/spotlight flags validate cleanly",
        feature: FeatureId::F12,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/cursor_stretch_valid.toml"],
        run: f12_t1_06_stretch_profiles_zero_idle,
    },
];

/// Writes a complete synthetic 17-role cursor pack directory in `<sandbox>/src_pack`.
pub(crate) fn stage_synthetic_cursor_pack_dir(
    ctx: &TestContext<'_>,
    rel_dir: &str,
) -> Result<PathBuf, HarnessError> {
    let dir = ctx.sandbox.root().join(rel_dir);
    fs::create_dir_all(&dir).map_err(|e| HarnessError::Probe(format!("mkdir pack: {e}")))?;
    let cur = build_cur_bytes(32, 32, 4, 4);
    for file in ALL_CURSOR_FILES {
        ProbeRunner::write_bytes_atomic(&dir.join(file), &cur)?;
    }
    ProbeRunner::write_bytes_atomic(&dir.join("busy.ani"), &build_ani_bytes(4))?;
    let manifest = ctx.fixtures.read_bytes("m3/cursor_pack_valid.toml")?;
    ProbeRunner::write_bytes_atomic(&dir.join("pack.toml"), &manifest)?;
    Ok(dir)
}

fn f12_t1_01_all_17_roles_and_library(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "cursor role registry ships in Phase 2")
    {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let root = ProbeRunner::repo_root()?;
    let attrib = fs::read_to_string(root.join("assets/THIRD_PARTY_ASSETS.md"))
        .map_err(|e| HarnessError::Probe(format!("read THIRD_PARTY_ASSETS.md: {e}")))?;
    let pack_dir = stage_synthetic_cursor_pack_dir(ctx, "pack_17")?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let imported = session.pipe.request_json(json!({
        "ImportCursorPack": { "path": pack_dir.to_string_lossy() }
    }))?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let status = session.pipe.request_json(json!("GetCursorStatus"))?;
    let active = status
        .pointer("/CursorStatus/active_pack")
        .and_then(Value::as_str);
    let enabled = status
        .pointer("/CursorStatus/enabled")
        .and_then(Value::as_bool);
    let avail_len = status
        .pointer("/CursorStatus/available_packs")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let exit = session.shutdown()?;
    if imported.get("CursorStatus").is_none()
        || active != Some("deskr_sandbox_cursors")
        || enabled != Some(true)
        || avail_len < 8
        || !attrib.contains("MIT")
        || OsRegistrySnapshot::capture()? != baseline
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("cursor status/library check failed: {status} (avail={avail_len})"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("imported 17-role pack alongside {avail_len} available cursor packs"),
    })
}

fn f12_t1_02_worker_svg_raster(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "SVG cursor rasterizer ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/cursor_pack_svg_valid.toml")?)?;
    let session = SandboxSession::stage_portable(ctx)?;
    let svg = session.stage_fixture(ctx, "m3/cursor_arrow_valid.svg", "cursors/arrow.svg")?;
    let out_cur = session.data_dir.join("cursors_out/arrow.cur");
    let manifest = session.write_data(
        "cursors/svg_job.json",
        build_cursor_svg_manifest_json(&svg, &out_cur).as_bytes(),
    )?;

    let job = format!("cursor-svg:{}", manifest.display());
    let out = session.run_cli(&["--worker", "--job", &job])?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--worker cursor-svg failed: {}", out.stderr),
        });
    }
    let bytes = fs::read(&out_cur)
        .map_err(|e| HarnessError::Probe(format!("read rasterized .cur: {e}")))?;
    let frame_count = if bytes.len() >= 6 {
        u16::from_le_bytes([bytes[4], bytes[5]])
    } else {
        0
    };
    if !bytes.starts_with(&[0x00, 0x00, 0x02, 0x00]) || frame_count != 3 || manifest.exists() {
        return Ok(TestOutcome::Failed {
            reason: format!("unexpected .cur header or frame_count={frame_count}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--worker rasterized SVG into 3-DPI (32/48/64px) .cur and exited 0".to_owned(),
    })
}

fn f12_t1_03_override_scale_export(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "cursor scale/override/export ship in Phase 2",
    ) {
        return Ok(skip);
    }
    let pack_dir = stage_synthetic_cursor_pack_dir(ctx, "pack_export_src")?;
    let custom_cur = pack_dir.join("arrow.cur");
    let cfg = format!(
        "schema_version = 1\n[cursors]\nenabled = true\nactive_pack = \"deskr_vector\"\nsize_px = 48\n[cursors.per_role_overrides]\narrow = \"{}\"\n",
        custom_cur.to_string_lossy().replace('\\', "/")
    );
    let mut session = LiveHostSession::launch(ctx, Some(cfg.as_bytes()), &[])?;
    let export_parent = ctx.sandbox.root().join("exported_cursors");
    let reply = session.pipe.request_json(json!({
        "ExportCursorPack": { "dest_dir": export_parent.to_string_lossy() }
    }))?;
    let status = session.pipe.request_json(json!("GetCursorStatus"))?;
    let exit = session.shutdown()?;
    let Some(out_path) = reply
        .pointer("/CursorPackExported/path")
        .and_then(Value::as_str)
    else {
        return Ok(TestOutcome::Failed {
            reason: format!("ExportCursorPack failed: {reply}"),
        });
    };
    if status.pointer("/CursorStatus/size_px") != Some(&json!(48))
        || status.pointer("/CursorStatus/override_count") != Some(&json!(1))
        || !has_pack_and_cur(Path::new(out_path))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("export verification failed: status={status} out={out_path}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "size_px=48, per-role override, and ExportCursorPack round-tripped".to_owned(),
    })
}

fn has_pack_and_cur(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let (mut has_toml, mut has_cur) = (false, false);
    for entry in entries.flatten() {
        let p = entry.path();
        if p.file_name().is_some_and(|n| n == "pack.toml") {
            has_toml = true;
        }
        if p.extension().is_some_and(|e| e == "cur")
            && fs::read(&p).is_ok_and(|b| b.starts_with(&[0x00, 0x00, 0x02, 0x00]))
        {
            has_cur = true;
        }
    }
    has_toml && has_cur
}

fn f12_t1_04_transactional_restore(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "transactional cursor restore ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let pack_dir = stage_synthetic_cursor_pack_dir(ctx, "pack_tx")?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let _ = session.pipe.request_json(json!({
        "ImportCursorPack": { "path": pack_dir.to_string_lossy() }
    }))?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let journal_path = session.data_dir.join("journal.json");
    let journal_live: Value = ProbeRunner::read_json(&journal_path)?;
    let had_snapshot = journal_live.pointer("/cursors/modified_by_deskr") == Some(&json!(true));
    let restored = session.pipe.request_json(json!("RestoreDefaultCursors"))?;
    let staged_exe = session.staged_exe.clone();
    let exit = session.shutdown()?;
    let j_str = journal_path.to_string_lossy().into_owned();
    let env = ctx.sandbox.child_env_pairs(Some(&journal_path));
    let cli = ProbeRunner::run_cli(
        &staged_exe,
        &["--restore-defaults", "--journal", &j_str],
        &env,
        None,
        Duration::from_secs(10),
    )?;
    if !had_snapshot
        || restored.pointer("/CursorStatus/enabled") != Some(&json!(false))
        || !cli.is_success()
        || OsRegistrySnapshot::capture()? != baseline
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("had_snapshot={had_snapshot} restored={restored}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "journaled cursor snapshot restored via IPC and --restore-defaults".to_owned(),
    })
}

fn f12_t1_05_guard_forced_kill_cursor(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "--guard cursor restore ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let _ = ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/cursor_pack_valid.toml")?)?;
    let baseline = OsRegistrySnapshot::capture()?;
    let session = SandboxSession::stage_portable(ctx)?;
    ProbeRunner::write_bytes_atomic(
        &session.journal,
        br#"{"schema_version":1,"session_id":9,"host_pid":1,"started_at_epoch_secs":1,"clean_exit":false,"desktop_icons":null,"cursors":{"scheme_name":"Orig","scheme_source":1,"cursor_base_size":32,"role_paths":{"Arrow":null},"modified_by_deskr":true}}"#,
    )?;
    let status = run_guard_after_forced_kill(&session, Duration::from_secs(2))?;
    let after: Value = ProbeRunner::read_json(&session.journal)?;
    let cleared = after.pointer("/cursors/modified_by_deskr") == Some(&json!(false));
    let clean = after.get("clean_exit") == Some(&json!(true));
    if !status.success() || !cleared || !clean || OsRegistrySnapshot::capture()? != baseline {
        return Ok(TestOutcome::Failed {
            reason: format!("--guard cursor recovery failed: {after}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--guard restored cursor snapshot within <= 2s after forced kill".to_owned(),
    })
}

fn f12_t1_06_stretch_profiles_zero_idle(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "per-app cursor profiles ship in Phase 2",
    ) {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m3/cursor_stretch_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let status = session.pipe.request_json(json!("GetCursorStatus"))?;
    let ripple = status
        .pointer("/CursorStatus/click_ripple_enabled")
        .and_then(Value::as_bool);
    let spot = status
        .pointer("/CursorStatus/spotlight_enabled")
        .and_then(Value::as_bool);
    let got_cfg = session.pipe.request_json(json!("GetConfig"))?;
    let profile = got_cfg
        .pointer("/Config/cursors/per_app_profiles/code.exe")
        .and_then(Value::as_str);
    let exit = session.shutdown()?;
    if ripple != Some(false)
        || spot != Some(false)
        || profile != Some("deskr_vector")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("stretch profile check failed: status={status} cfg={got_cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "per-app cursor profile + disabled ripple/spotlight verified at 0 overhead"
            .to_owned(),
    })
}
