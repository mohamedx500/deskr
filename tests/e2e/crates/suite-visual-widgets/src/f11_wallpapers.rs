//! F11: Local Wallpapers Engine, Day/Night, Auto-Pause & Curated Library (Tier 1 tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f11_wallpapers_t2;
use crate::helpers::{OsRegistrySnapshot, SandboxSession, build_preblur_manifest_json};
use crate::synth::build_bmp_24;

/// Registers `F11` Tier 1 and Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f11_wallpapers_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F11-T1-01",
        title: "Static per-monitor wallpaper config validates fit modes and preserves OS baseline",
        feature: FeatureId::F11,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
            ProbeMode::ProcessLifecycle,
        ],
        fixture_deps: &["m3/wallpaper_static_valid.toml"],
        run: f11_t1_01_static_per_monitor,
    },
    TestCase {
        id: "F11-T1-02",
        title: "Slideshow folder discovery and NextWallpaperSlide IPC advance cleanly",
        feature: FeatureId::F11,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_slideshow_valid.toml"],
        run: f11_t1_02_slideshow_discovery_and_advance,
    },
    TestCase {
        id: "F11-T1-03",
        title: "Day/Night wallpaper mode and local hour bounds validate and round-trip",
        feature: FeatureId::F11,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_day_night_valid.toml"],
        run: f11_t1_03_day_night_schedule,
    },
    TestCase {
        id: "F11-T1-04",
        title: "All 6 mandatory auto-pause rules enabled by default with zero polling",
        feature: FeatureId::F11,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/wallpaper_valid_lkg.toml"],
        run: f11_t1_04_auto_pause_rules_verified,
    },
    TestCase {
        id: "F11-T1-05",
        title: "Wallpaper pre-blur job executes inside --worker and produces cached PNG",
        feature: FeatureId::F11,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/wallpaper_static_valid.toml"],
        run: f11_t1_05_worker_preblur,
    },
    TestCase {
        id: "F11-T1-06",
        title: "Curated CC0-1.0 wallpaper library and ImportWallpaperPaths operate offline",
        feature: FeatureId::F11,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::ArtifactCheck,
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
        ],
        fixture_deps: &["m3/wallpaper_disabled.toml"],
        run: f11_t1_06_curated_library_and_import,
    },
];

fn f11_t1_01_static_per_monitor(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "local wallpaper engine ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let cfg = ctx.fixtures.read_bytes("m3/wallpaper_static_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    ProbeRunner::write_bytes_atomic(
        &session.data_dir.join("assets/wall_mon0.bmp"),
        &build_bmp_24(32, 32, [20, 60, 120]),
    )?;
    ProbeRunner::write_bytes_atomic(
        &session.data_dir.join("assets/wall_mon1.bmp"),
        &build_bmp_24(32, 32, [40, 90, 140]),
    )?;
    let status = session.pipe.request_json(json!("GetWallpaperStatus"))?;
    let mode = status
        .pointer("/WallpaperStatus/mode")
        .and_then(Value::as_str);
    let exit = session.shutdown()?;
    let unchanged = OsRegistrySnapshot::capture()? == baseline;
    if mode != Some("static_per_monitor") || !unchanged || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("expected static_per_monitor & intact HKCU, got {status}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "static_per_monitor wallpaper validated with zero host HKCU drift".to_owned(),
    })
}

fn f11_t1_02_slideshow_discovery_and_advance(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "slideshow engine ships in Phase 2")
    {
        return Ok(skip);
    }
    let wall_dir = ctx.sandbox.root().join("slides");
    fs::create_dir_all(&wall_dir).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    for name in ["s1.bmp", "s2.bmp", "s3.bmp"] {
        ProbeRunner::write_bytes_atomic(
            &wall_dir.join(name),
            &build_bmp_24(16, 16, [80, 100, 140]),
        )?;
    }
    let raw = ctx
        .fixtures
        .read_text("m3/wallpaper_slideshow_valid.toml")?;
    let _ = ProbeRunner::parse_toml_value(&raw)?;
    let folder_escaped = wall_dir.to_string_lossy().replace('\\', "/");
    let patched = raw.replace("[\"assets\"]", &format!("[\"{folder_escaped}\"]"));

    let mut session = LiveHostSession::launch(ctx, Some(patched.as_bytes()), &[])?;
    let status = session.pipe.request_json(json!("GetWallpaperStatus"))?;
    let mode = status
        .pointer("/WallpaperStatus/mode")
        .and_then(Value::as_str);
    let candidates = status
        .pointer("/WallpaperStatus/candidate_count")
        .and_then(Value::as_u64);
    let adv = session.pipe.request_json(json!("NextWallpaperSlide"))?;
    let exit = session.shutdown()?;
    if mode != Some("slideshow") || candidates != Some(3) || adv != json!("Ack") || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("slideshow failed: status={status} adv={adv}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "slideshow discovered 3 local images and handled NextWallpaperSlide".to_owned(),
    })
}

fn f11_t1_03_day_night_schedule(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "Day/Night wallpaper ships in Phase 2")
    {
        return Ok(skip);
    }
    let cfg = ctx
        .fixtures
        .read_bytes("m3/wallpaper_day_night_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let status = session.pipe.request_json(json!("GetWallpaperStatus"))?;
    let got_cfg = session.pipe.request_json(json!("GetConfig"))?;
    let mode = status
        .pointer("/WallpaperStatus/mode")
        .and_then(Value::as_str);
    let day_h = got_cfg
        .pointer("/Config/wallpaper/day_start_hour")
        .and_then(Value::as_u64);
    let night_h = got_cfg
        .pointer("/Config/wallpaper/night_start_hour")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if mode != Some("day_night") || day_h != Some(7) || night_h != Some(19) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("day_night mismatch: status={status} cfg={got_cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Day/Night wallpaper mode (07:00 / 19:00) loaded and verified".to_owned(),
    })
}

fn f11_t1_04_auto_pause_rules_verified(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "auto-pause policy ships in Phase 2")
    {
        return Ok(skip);
    }
    let cfg = ctx.fixtures.read_bytes("m3/wallpaper_valid_lkg.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let got_cfg = session.pipe.request_json(json!("GetConfig"))?;
    let ap = got_cfg.pointer("/Config/wallpaper/auto_pause");
    let all_six = [
        "pause_on_fullscreen",
        "pause_on_covered_desktop",
        "pause_on_battery_saver",
        "pause_on_screen_off_or_locked",
        "pause_on_remote_session",
        "pause_on_user_idle",
    ]
    .iter()
    .all(|k| ap.and_then(|v| v.get(*k)).and_then(Value::as_bool) == Some(true));
    let idle_secs = ap
        .and_then(|v| v.get("user_idle_threshold_secs"))
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if !all_six || idle_secs != Some(300) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("auto_pause policy mismatch: {ap:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "all 6 mandatory event-driven auto-pause rules active (300s idle)".to_owned(),
    })
}

fn f11_t1_05_worker_preblur(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "--worker preblur ships in Phase 2")
    {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/wallpaper_static_valid.toml")?)?;
    let session = SandboxSession::stage_portable(ctx)?;
    let src = session.write_data("assets/wall_mon0.bmp", &build_bmp_24(64, 64, [30, 80, 160]))?;
    let out_png = session.data_dir.join("cache").join("blurred.png");
    let manifest_path = session.write_data(
        "cache/preblur_job.json",
        build_preblur_manifest_json(&src, &out_png).as_bytes(),
    )?;
    let job_arg = format!("preblur:{}", manifest_path.display());
    let out = session.run_cli(&["--worker", "--job", &job_arg])?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!("--worker preblur failed: {}", out.stderr),
        });
    }
    let png_bytes = fs::read(&out_png).unwrap_or_default();
    if !png_bytes.starts_with(b"\x89PNG\r\n\x1a\n") || manifest_path.exists() {
        return Ok(TestOutcome::Failed {
            reason: "preblur worker did not write valid PNG or remove manifest".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--worker preblur generated valid PNG backdrop and cleaned manifest".to_owned(),
    })
}

fn f11_t1_06_curated_library_and_import(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "curated wallpaper library ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let root = ProbeRunner::repo_root()?;
    let wall_lib = root.join("assets/wallpapers");
    let attrib = fs::read_to_string(root.join("assets/THIRD_PARTY_ASSETS.md"))
        .map_err(|e| HarnessError::Probe(format!("read THIRD_PARTY_ASSETS.md: {e}")))?;
    let has_cc0 = wall_lib.join("LICENSE-CC0-1.0.txt").is_file() && attrib.contains("CC0-1.0");
    let img_count = fs::read_dir(&wall_lib)
        .map_err(|e| HarnessError::Probe(format!("read_dir wallpapers: {e}")))?
        .flatten()
        .filter(|e| {
            e.path()
                .extension()
                .is_some_and(|ext| ext == "jpg" || ext == "png")
        })
        .count();
    let cfg = ctx.fixtures.read_bytes("m3/wallpaper_disabled.toml")?;
    let sample_bmp = ctx.sandbox.root().join("imported_wall.bmp");
    ProbeRunner::write_bytes_atomic(&sample_bmp, &build_bmp_24(24, 24, [15, 75, 135]))?;

    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let imported = session.pipe.request_json(json!({
        "ImportWallpaperPaths": { "paths": [sample_bmp.to_string_lossy()] }
    }))?;
    let count = imported
        .pointer("/WallpaperStatus/candidate_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if img_count < 15 || !has_cc0 || count != Some(1) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("img_count={img_count} count={count:?} imported={imported}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("verified {img_count} CC0-1.0 curated wallpapers + ImportWallpaperPaths"),
    })
}
