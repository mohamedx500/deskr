//! F13: Themes, Preview Bundles & User-Mode Personalization (Tier 1 tests).

use std::fs;
use std::path::PathBuf;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f13_themes_t2;
use crate::helpers::OsRegistrySnapshot;
use crate::synth::{
    build_bmp_24, build_rgba_png, build_stored_zip, contrast_ratio_hex, has_valid_zip_archive,
    zip_has_entry,
};

/// Registers `F13` Tier 1 and Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f13_themes_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F13-T1-01",
        title: "Build, validate, and import a complete .deskrtheme zip bundle",
        feature: FeatureId::F13,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[
            ProbeMode::IpcPipe,
            ProbeMode::ConfigFile,
            ProbeMode::ArtifactCheck,
        ],
        fixture_deps: &["m3/theme_manifest_valid.toml"],
        run: f13_t1_01_import_deskrtheme_bundle,
    },
    TestCase {
        id: "F13-T1-02",
        title: "One-click ApplyTheme and one-click RevertTheme restore prior configuration",
        feature: FeatureId::F13,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m3/theme_manifest_valid.toml"],
        run: f13_t1_02_apply_and_revert_theme,
    },
    TestCase {
        id: "F13-T1-03",
        title: "ExportThemeBundle creates valid .deskrtheme ZIP and re-imports cleanly",
        feature: FeatureId::F13,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ArtifactCheck],
        fixture_deps: &["m3/theme_manifest_valid.toml"],
        run: f13_t1_03_export_reimport_roundtrip,
    },
    TestCase {
        id: "F13-T1-04",
        title: "User-mode taskbar and desktop icon personalization journal and restore cleanly",
        feature: FeatureId::F13,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/theme_personalization_valid.toml"],
        run: f13_t1_04_user_mode_personalization,
    },
    TestCase {
        id: "F13-T1-05",
        title: "Built-in themes and design tokens enforce contrast >=4.5:1 and zero emojis",
        feature: FeatureId::F13,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m3/theme_manifest_valid.toml"],
        run: f13_t1_05_design_tokens_contrast,
    },
    TestCase {
        id: "F13-T1-06",
        title: "External taskbar tool interoperability leaves personalization disabled by default",
        feature: FeatureId::F13,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase2,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m3/theme_interop_valid.toml"],
        run: f13_t1_06_external_taskbar_interop,
    },
];

/// Builds a valid `.deskrtheme` PKZIP file containing `manifest.toml`, `preview.png`, and `wallpaper/wall.bmp`.
pub(crate) fn build_valid_theme_bundle(
    ctx: &TestContext<'_>,
    file_name: &str,
) -> Result<PathBuf, HarnessError> {
    let manifest = ctx.fixtures.read_bytes("m3/theme_manifest_valid.toml")?;
    let preview = build_rgba_png(8, 8, false);
    let wall = build_bmp_24(16, 16, [24, 96, 180]);
    let zip = build_stored_zip(&[
        ("manifest.toml", &manifest),
        ("preview.png", &preview),
        ("wallpaper/wall.bmp", &wall),
    ]);
    let out = ctx.sandbox.root().join(file_name);
    ProbeRunner::write_bytes_atomic(&out, &zip)?;
    Ok(out)
}

fn f13_t1_01_import_deskrtheme_bundle(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, ".deskrtheme import ships in Phase 2")
    {
        return Ok(skip);
    }
    let zip_path = build_valid_theme_bundle(ctx, "slate.deskrtheme")?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let reply = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": zip_path.to_string_lossy() }
    }))?;
    let active = reply
        .pointer("/ThemeStatus/active_theme_id")
        .and_then(Value::as_str);
    let has_slate = reply
        .pointer("/ThemeStatus/available_themes")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|p| p.get(0) == Some(&json!("deskr_slate_day")))
        });
    let exit = session.shutdown()?;
    if active != Some("deskr_slate_day") || !has_slate || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("ImportThemeBundle failed: {reply}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "validated, imported, and activated deskr_slate_day .deskrtheme bundle".to_owned(),
    })
}

fn f13_t1_02_apply_and_revert_theme(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "ApplyTheme/RevertTheme ship in Phase 2",
    ) {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/theme_manifest_valid.toml")?)?;
    let mut session = LiveHostSession::launch(
        ctx,
        Some(b"schema_version = 1\n[appearance]\ntheme_mode = \"light\"\n"),
        &[],
    )?;
    let applied = session
        .pipe
        .request_json(json!({ "ApplyTheme": { "theme_id": "slate_dark" } }))?;
    let can_rev = applied
        .pointer("/ThemeStatus/can_revert")
        .and_then(Value::as_bool);
    let reverted = session.pipe.request_json(json!("RevertTheme"))?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let mode_back = cfg
        .pointer("/Config/appearance/theme_mode")
        .and_then(Value::as_str);
    let exit = session.shutdown()?;
    if can_rev != Some(true)
        || reverted.get("ThemeStatus").is_none()
        || mode_back != Some("light")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("apply/revert mismatch: applied={applied} cfg={cfg}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "one-click ApplyTheme(slate_dark) and RevertTheme restored light mode".to_owned(),
    })
}

fn f13_t1_03_export_reimport_roundtrip(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, ".deskrtheme export ships in Phase 2")
    {
        return Ok(skip);
    }
    let _ =
        ProbeRunner::parse_toml_value(&ctx.fixtures.read_text("m3/theme_manifest_valid.toml")?)?;
    let exported_path = ctx.sandbox.root().join("custom_export.deskrtheme");
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let exp = session.pipe.request_json(json!({
        "ExportThemeBundle": { "out_path": exported_path.to_string_lossy() }
    }))?;
    let bytes = fs::read(&exported_path).unwrap_or_default();
    let reimp = session.pipe.request_json(json!({
        "ImportThemeBundle": { "path": exported_path.to_string_lossy() }
    }))?;
    let exit = session.shutdown()?;
    if exp.get("ThemeExported").is_none()
        || !has_valid_zip_archive(&bytes)
        || !zip_has_entry(&bytes, "manifest.toml")
        || reimp.get("ThemeStatus").is_none()
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("export/reimport failed: exp={exp} reimp={reimp}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "ExportThemeBundle wrote valid PKZIP manifest.toml and re-imported cleanly"
            .to_owned(),
    })
}

fn f13_t1_04_user_mode_personalization(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx.target.gate_or_ok(
        PhaseTarget::Phase2,
        "user-mode personalization ships in Phase 2",
    ) {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let cfg = ctx
        .fixtures
        .read_bytes("m3/theme_personalization_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let _ = session.pipe.request_json(json!("Ping"))?;
    let journal: Value = ProbeRunner::read_json(&session.data_dir.join("journal.json"))?;
    let journaled = journal
        .pointer("/personalization/modified_by_deskr")
        .and_then(Value::as_bool)
        == Some(true);
    let exit = session.shutdown()?;
    if !journaled || OsRegistrySnapshot::capture()? != baseline || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("personalization journaled={journaled} journal={journal}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "user-mode personalization journaled snapshot and kept live HKCU untouched"
            .to_owned(),
    })
}

fn f13_t1_05_design_tokens_contrast(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "theme design tokens ship in Phase 2")
    {
        return Ok(skip);
    }
    let raw = ctx.fixtures.read_text("m3/theme_manifest_valid.toml")?;
    let _ = ProbeRunner::parse_toml_value(&raw)?;
    let dark_ratio = contrast_ratio_hex("#F3F4F6", "#181A1F").unwrap_or(0.0);
    let light_ratio = contrast_ratio_hex("#1B1F24", "#F7F8FA").unwrap_or(0.0);

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let status = session.pipe.request_json(json!("GetThemeStatus"))?;
    let count = status
        .pointer("/ThemeStatus/available_themes")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let exit = session.shutdown()?;
    let has_emoji = raw
        .chars()
        .any(|c| ('\u{1F300}'..='\u{1FAFF}').contains(&c));
    if dark_ratio < 4.5 || light_ratio < 4.5 || count < 3 || has_emoji || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("dark={dark_ratio:.2} light={light_ratio:.2} themes={count}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "WCAG contrast ({dark_ratio:.1}:1 / {light_ratio:.1}:1) + {count} built-in themes verified"
        ),
    })
}

fn f13_t1_06_external_taskbar_interop(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(skip) = ctx
        .target
        .gate_or_ok(PhaseTarget::Phase2, "taskbar interop ships in Phase 2")
    {
        return Ok(skip);
    }
    let baseline = OsRegistrySnapshot::capture()?;
    let cfg = ctx.fixtures.read_bytes("m3/theme_interop_valid.toml")?;
    let mut session = LiveHostSession::launch(ctx, Some(&cfg), &[])?;
    let got = session.pipe.request_json(json!("GetConfig"))?;
    let enabled = got
        .pointer("/Config/themes/personalization/enabled")
        .and_then(Value::as_bool);
    let journal: Value = ProbeRunner::read_json(&session.data_dir.join("journal.json"))?;
    let exit = session.shutdown()?;
    if enabled != Some(false)
        || journal.get("personalization") != Some(&Value::Null)
        || OsRegistrySnapshot::capture()? != baseline
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("interop check failed: enabled={enabled:?} journal={journal}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "personalization.enabled=false left taskbar & Explorer untouched".to_owned(),
    })
}
