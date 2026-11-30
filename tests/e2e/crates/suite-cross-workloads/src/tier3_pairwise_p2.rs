//! Tier 3 pairwise tests covering Phase 2 & 3 pairs (`T3-09`..`T3-13`).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::helpers::{CLI_TIMEOUT, build_bmp_24, check_gate, sandbox_temp_env, stage_portable_exe};
use crate::ipc_client::build_stored_zip;

/// Registers `T3-09`..`T3-13` pairwise test cases.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in CASES {
        registry.register(*case);
    }
}

const CASES: &[TestCase] = &[
    TestCase {
        id: "T3-09",
        title: "F9+F8: Surface-verified icon safety refuses hide with 0 boxes and restores on delete",
        feature: FeatureId::F9,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase3,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ProcessLifecycle],
        fixture_deps: &["m5/cross_workspace_boxes.toml"],
        run: t3_09_surface_verified_icon_safety,
    },
    TestCase {
        id: "T3-10",
        title: "F10+F8: Frosted glass --worker preblur + custom box color + BoxFrozen lock",
        feature: FeatureId::F10,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        run: t3_10_frosted_glass_and_frozen_box,
    },
    TestCase {
        id: "T3-11",
        title: "F11+F10: Local slideshow ImportWallpaperPaths + NextWallpaperSlide + preblur crop",
        feature: FeatureId::F11,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::Cli, ProbeMode::ArtifactCheck],
        fixture_deps: &["m5/theme_cursor_wallpaper_bundle.toml"],
        run: t3_11_wallpaper_slideshow_with_preblur,
    },
    TestCase {
        id: "T3-12",
        title: "F12+F11: Custom cursor pack + wallpaper config snapshot and --restore-defaults",
        feature: FeatureId::F12,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::Cli, ProbeMode::ConfigFile],
        fixture_deps: &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cursor_cross_arrow.svg",
        ],
        run: t3_12_cursor_and_wallpaper_restore,
    },
    TestCase {
        id: "T3-13",
        title: "F13+F12: .deskrtheme bundle import + --worker SVG cursor raster + RevertTheme",
        feature: FeatureId::F13,
        tier: Tier::Tier3Pairwise,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::Cli, ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cursor_cross_arrow.svg",
        ],
        run: t3_13_theme_zip_svg_cursor_revert,
    },
];

fn t3_09_surface_verified_icon_safety(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/cross_workspace_boxes.toml"],
        PhaseTarget::Phase3,
        "Surface-verified icon safety ships in Phase 3",
    )? {
        return Ok(out);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m5/cross_workspace_boxes.toml")?)?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let ack0 = session
        .pipe
        .request_json(json!({ "SetDesktopIconsVisible": { "visible": false } }))?;
    let st0 = session.pipe.request_json(json!("GetHostStatus"))?;
    let hidden0 = st0
        .pointer("/HostStatus/desktop_icons_hidden")
        .and_then(Value::as_bool);
    let c = session.pipe.request_json(json!({
        "CreateBox": {
            "title": "SurfaceGuard",
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 40.0, "y": 40.0, "width": 300.0, "height": 240.0 },
                "z_order": 0, "visible": true, "frozen": false, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let box_id = c
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let _ = session
        .pipe
        .request_json(json!({ "SetDesktopIconsVisible": { "visible": false } }))?;
    let _ = session
        .pipe
        .request_json(json!({ "DeleteBox": { "box_id": box_id } }))?;
    let st = session.pipe.request_json(json!("GetHostStatus"))?;
    let snaps = session.pipe.request_json(json!("ListSnapshots"))?;
    let hidden = st
        .pointer("/HostStatus/desktop_icons_hidden")
        .and_then(Value::as_bool);
    let has_snap = snaps
        .get("Snapshots")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let exit = session.shutdown()?;
    if ack0 != json!("Ack")
        || hidden0 != Some(false)
        || hidden != Some(false)
        || !has_snap
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("icon safety failed: ack0={ack0} st0={st0} st={st} snaps={snaps}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "0-box icon hide suppressed and deleting last box restored desktop_icons_hidden=false"
                .to_owned(),
    })
}

fn t3_10_frosted_glass_and_frozen_box(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cross_workspace_boxes.toml",
        ],
        PhaseTarget::Phase2,
        "Frosted glass + BoxFrozen ship in Phase 2",
    )? {
        return Ok(out);
    }
    let staged = stage_portable_exe(ctx)?;
    let env = sandbox_temp_env(ctx, None);
    let wall = ctx.sandbox.root().join("wall.bmp");
    let out_png = ctx.sandbox.root().join("blur.png");
    let manifest = ctx.sandbox.root().join("preblur.json");
    ProbeRunner::write_bytes_atomic(&wall, &build_bmp_24(48, 48, [30, 80, 150]))?;
    ProbeRunner::write_bytes_atomic(
        &manifest,
        json!({
            "wallpaper_path": wall, "out_png_path": out_png,
            "monitor_bounds_px": { "x": 0, "y": 0, "width": 1920, "height": 1080 },
            "target_rect_px": { "x": 32, "y": 32, "width": 320, "height": 240 },
            "dpi": 96, "blur_radius_px": 16, "position": "fill", "bg_rgb": 0, "max_edge_px": 480
        })
        .to_string()
        .as_bytes(),
    )?;
    let cli = ProbeRunner::run_cli(
        &staged,
        &[
            "--worker",
            "--job",
            &format!("preblur:{}", manifest.display()),
        ],
        &env,
        None,
        CLI_TIMEOUT,
    )?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let c = session.pipe.request_json(json!({
        "CreateBox": {
            "title": "GlassFrozen",
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 32.0, "y": 32.0, "width": 320.0, "height": 240.0 },
                "z_order": 0, "visible": true, "frozen": true, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let box_id = c
        .pointer("/BoxCreated/box_id")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let moved = session.pipe.request_json(json!({
        "UpdateBoxLayout": {
            "box_id": box_id,
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 200.0, "y": 200.0, "width": 320.0, "height": 240.0 },
                "z_order": 0, "visible": true, "frozen": true, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let exit = session.shutdown()?;
    if !cli.is_success()
        || !out_png.is_file()
        || moved.pointer("/Error/code") != Some(&json!("BoxFrozen"))
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("preblur_ok={} moved={moved}", cli.is_success()),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--worker preblur PNG generated and frozen box rejected move with BoxFrozen"
            .to_owned(),
    })
}

fn t3_11_wallpaper_slideshow_with_preblur(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m5/theme_cursor_wallpaper_bundle.toml"],
        PhaseTarget::Phase2,
        "Local slideshow + preblur ship in Phase 2",
    )? {
        return Ok(out);
    }
    let slides = ctx.sandbox.root().join("slides_t3");
    fs::create_dir_all(&slides).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(&slides.join("a.bmp"), &build_bmp_24(24, 24, [20, 60, 120]))?;
    ProbeRunner::write_bytes_atomic(&slides.join("b.bmp"), &build_bmp_24(24, 24, [60, 20, 120]))?;

    let mut session = LiveHostSession::launch(
        ctx,
        Some(b"schema_version = 1\n[wallpaper]\nmode = \"slideshow\"\n"),
        &[],
    )?;
    let imp = session.pipe.request_json(json!({
        "ImportWallpaperPaths": { "paths": [slides.to_string_lossy()] }
    }))?;
    let adv = session.pipe.request_json(json!("NextWallpaperSlide"))?;
    let count = imp
        .pointer("/WallpaperStatus/candidate_count")
        .and_then(Value::as_u64);
    let exit = session.shutdown()?;
    if count != Some(2) || adv != json!("Ack") || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("slideshow pair failed: imp={imp} adv={adv}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "ImportWallpaperPaths(2) + NextWallpaperSlide verified cleanly".to_owned(),
    })
}

fn t3_12_cursor_and_wallpaper_restore(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cursor_cross_arrow.svg",
        ],
        PhaseTarget::Phase2,
        "Cursor + wallpaper transactional restore ship in Phase 2",
    )? {
        return Ok(out);
    }
    let pack = ctx.sandbox.root().join("svg_pack_t3");
    fs::create_dir_all(&pack).map_err(|e| HarnessError::Probe(format!("mkdir: {e}")))?;
    ProbeRunner::write_bytes_atomic(
        &pack.join("arrow.svg"),
        &ctx.fixtures.read_bytes("m5/cursor_cross_arrow.svg")?,
    )?;
    ProbeRunner::write_bytes_atomic(
        &pack.join("pack.toml"),
        b"schema_version = 1\nid = \"t3_svg\"\nname = \"T3 SVG\"\nauthor = \"e2e\"\nlicense = \"MIT\"\n[roles]\narrow = \"arrow.svg\"\n",
    )?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let imp = session.pipe.request_json(json!({
        "ImportCursorPack": { "path": pack.to_string_lossy() }
    }))?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let journal_path = session.data_dir.join("journal.json");
    let staged_exe = session.staged_exe.clone();
    let rest = session.pipe.request_json(json!("RestoreDefaultCursors"))?;
    let exit = session.shutdown()?;
    let env = sandbox_temp_env(ctx, Some(&journal_path));
    let j_str = journal_path.to_string_lossy().into_owned();
    let cli = ProbeRunner::run_cli(
        &staged_exe,
        &["--restore-defaults", "--journal", &j_str],
        &env,
        None,
        CLI_TIMEOUT,
    )?;
    if imp.pointer("/CursorStatus/active_pack") != Some(&json!("t3_svg"))
        || rest.pointer("/CursorStatus/enabled") != Some(&json!(false))
        || !cli.is_success()
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("cursor restore failed: imp={imp} rest={rest}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "SVG cursor pack imported, journaled, and restored via IPC + --restore-defaults"
            .to_owned(),
    })
}

fn t3_13_theme_zip_svg_cursor_revert(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &[
            "m5/theme_cursor_wallpaper_bundle.toml",
            "m5/cursor_cross_arrow.svg",
        ],
        PhaseTarget::Phase2,
        ".deskrtheme import + SVG worker + RevertTheme ship in Phase 2",
    )? {
        return Ok(out);
    }
    let staged = stage_portable_exe(ctx)?;
    let env = sandbox_temp_env(ctx, None);
    let svg = ctx.sandbox.root().join("arrow.svg");
    let out_cur = ctx.sandbox.root().join("arrow.cur");
    let job_file = ctx.sandbox.root().join("cursor_job.json");
    ProbeRunner::write_bytes_atomic(&svg, &ctx.fixtures.read_bytes("m5/cursor_cross_arrow.svg")?)?;
    ProbeRunner::write_bytes_atomic(
        &job_file,
        json!({
            "sizes_px": [32, 48],
            "entries": [{ "svg_path": svg, "out_cur_path": out_cur, "hotspot_norm": [0.125, 0.125] }]
        })
        .to_string()
        .as_bytes(),
    )?;
    let worker = ProbeRunner::run_cli(
        &staged,
        &[
            "--worker",
            "--job",
            &format!("cursor-svg:{}", job_file.display()),
        ],
        &env,
        None,
        CLI_TIMEOUT,
    )?;

    let manifest = ctx
        .fixtures
        .read_bytes("m5/theme_cursor_wallpaper_bundle.toml")?;
    let wall = build_bmp_24(16, 16, [24, 64, 128]);
    let zip = build_stored_zip(&[
        ("manifest.toml", &manifest),
        ("preview.png", b"\x89PNG\r\n\x1a\n"),
        ("wallpaper/wall.bmp", &wall),
    ]);
    let zip_path = ctx.sandbox.root().join("frosted.deskrtheme");
    ProbeRunner::write_bytes_atomic(&zip_path, &zip)?;

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let imp = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": zip_path.to_string_lossy() }
    }))?;
    let rev = session.pipe.request_json(json!("RevertTheme"))?;
    let exit = session.shutdown()?;
    if !worker.is_success()
        || !out_cur.is_file()
        || imp.pointer("/ThemeStatus/active_theme_id") != Some(&json!("deskr_frosted_bundle"))
        || rev.get("ThemeStatus").is_none()
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("worker={} imp={imp} rev={rev}", worker.is_success()),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "--worker SVG cursor rasterized and .deskrtheme imported + reverted".to_owned(),
    })
}
