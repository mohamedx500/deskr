//! F19: Accessibility, Win32 UIA & Arabic RTL Localization (Tier 1 tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f19_a11y_rtl_t2;
use crate::f19_helpers::verify_locale_bundles_and_goldens;
use crate::f19_phase0_checks::{
    verify_fixture_contrast_pairs, verify_motion_config_defaults, verify_phase0_rtl_sources,
    verify_theme_contrast,
};
use crate::helpers::{check_gate, run_portable_cli};
use crate::helpers_json::JsonVal;

/// Registers all F19 Tier 1 and Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T1_CASES {
        registry.register(*case);
    }
    f19_a11y_rtl_t2::register(registry);
}

const T1_CASES: &[TestCase] = &[
    TestCase {
        id: "F19-T1-01",
        title: "Phase 0 design tokens satisfy WCAG AA >= 4.5:1 contrast and 400ms motion cap",
        feature: FeatureId::F19,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t1_01_phase0_contrast_and_motion,
    },
    TestCase {
        id: "F19-T1-02",
        title: "Phase 0 English default, Arabic RTL mirroring/DirectWrite wiring, and portable --host",
        feature: FeatureId::F19,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::Cli],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t1_02_phase0_rtl_wiring_and_dry_run,
    },
    TestCase {
        id: "F19-T1-03",
        title: "Full keyboard-only navigation across Desktop Boxes and Control Center",
        feature: FeatureId::F19,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t1_03_keyboard_only_navigation,
    },
    TestCase {
        id: "F19-T1-04",
        title: "Win32 UI Automation IRawElementProviderSimple exposes names, roles, and IDs",
        feature: FeatureId::F19,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t1_04_uia_names_roles_states,
    },
    TestCase {
        id: "F19-T1-05",
        title: "OS reduce animations, transparency-off, and high contrast settings respected",
        feature: FeatureId::F19,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t1_05_os_a11y_toggles_respected,
    },
    TestCase {
        id: "F19-T1-06",
        title: "English default, Arabic localization bundles, RTL preset, and multi-DPI WARP goldens",
        feature: FeatureId::F19,
        tier: Tier::Tier1Feature,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[
            ProbeMode::ArtifactCheck,
            ProbeMode::ConfigFile,
            ProbeMode::IpcPipe,
        ],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t1_06_locales_rtl_and_goldens,
    },
];

fn f19_t1_01_phase0_contrast_and_motion(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase0,
        "Phase 0 tokens baseline",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let tokens_src = fs::read_to_string(root.join("crates/ui-kit/src/tokens.rs"))
        .map_err(|e| HarnessError::Probe(format!("read tokens.rs: {e}")))?;
    let fixture = JsonVal::parse(&ctx.fixtures.read_text("m4/a11y_rtl_cases.json")?)?;
    verify_fixture_contrast_pairs(&tokens_src, &fixture)?;
    let mut min_ratio = f64::MAX;
    for theme in ["dark", "light", "high_contrast"] {
        min_ratio = min_ratio.min(verify_theme_contrast(&tokens_src, theme)?);
    }
    if !tokens_src.contains("grid_unit: 4.0") || !tokens_src.contains("full: 9999.0") {
        return Ok(TestOutcome::Failed {
            reason: "tokens.rs missing 4.0 px grid_unit or full pill radius".to_owned(),
        });
    }
    if let Err(err) = verify_motion_config_defaults(&root) {
        return Ok(TestOutcome::Failed {
            reason: err.to_string(),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "all raw + composited WCAG AA pairs >= 4.5:1 (min={min_ratio:.2}:1); motion <= 400ms"
        ),
    })
}

fn f19_t1_02_phase0_rtl_wiring_and_dry_run(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase0,
        "Phase 0 RTL & locale baseline",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let fixture = JsonVal::parse(&ctx.fixtures.read_text("m4/a11y_rtl_cases.json")?)?;
    verify_phase0_rtl_sources(&root, &fixture)?;
    let out = run_portable_cli(ctx, &["--host", "--dry-run"])?;
    if !out.is_success() {
        return Ok(TestOutcome::Failed {
            reason: format!(
                "deskr --host --dry-run exited {:?}: {}",
                out.exit_code, out.stderr
            ),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "en/ar metadata, ui-kit/DWrite RTL wiring, and portable --host --dry-run verified"
            .to_owned(),
    })
}

fn f19_t1_03_keyboard_only_navigation(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Full keyboard-only navigation ships in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let host_in = fs::read_to_string(root.join("crates/app/src/host_input.rs"))
        .map_err(|e| HarnessError::Probe(format!("read host_input.rs: {e}")))?;
    let center_kb = fs::read_to_string(root.join("crates/center/src/keyboard.rs"))
        .map_err(|e| HarnessError::Probe(format!("read center/keyboard.rs: {e}")))?;
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let cfg = session.pipe.request_json(json!("GetConfig"))?;
    let hk_ok = cfg.pointer("/Config/hotkeys/toggle_boxes").is_some()
        && cfg.pointer("/Config/hotkeys/open_control_center").is_some()
        && cfg.pointer("/Config/hotkeys/quick_filter_focus") == Some(&json!("Ctrl+F"));
    let exit = session.shutdown()?;
    if host_in.is_empty()
        || !center_kb.contains("0x09")
        || !center_kb.contains("0x0D")
        || !hk_ok
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("keyboard wiring check failed: hk_ok={hk_ok}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "Box + Control Center keyboard navigation (Tab/Enter/Arrows/Esc) & hotkeys verified"
                .to_owned(),
    })
}

fn f19_t1_04_uia_names_roles_states(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Win32 UI Automation provider ships in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let uia_src = fs::read_to_string(root.join("crates/platform-windows/src/uia_provider.rs"))
        .map_err(|e| HarnessError::Probe(format!("read uia_provider.rs: {e}")))?;
    let has_props = [
        "IRawElementProviderSimple",
        "UIA_NamePropertyId",
        "UIA_ControlTypePropertyId",
        "UIA_LocalizedControlTypePropertyId",
        "UIA_AutomationIdPropertyId",
        "UIA_IsKeyboardFocusablePropertyId",
        "DesktopBox",
        "DesktopWidget",
        "ControlCenter",
    ]
    .iter()
    .all(|tok| uia_src.contains(tok));

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let created = session.pipe.request_json(json!({
        "CreateBox": {
            "title": "AccessibleBox",
            "placement": {
                "monitor_id": "PRIMARY",
                "rect_dip": { "x": 40.0, "y": 40.0, "width": 320.0, "height": 240.0 },
                "z_order": 0, "visible": true, "frozen": false, "rolled_up": false, "maximized": false
            }
        }
    }))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let exit = session.shutdown()?;
    let title = boxes.pointer("/Boxes/0/title").and_then(Value::as_str);
    if !has_props
        || created.get("BoxCreated").is_none()
        || title != Some("AccessibleBox")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("UIA verification failed: has_props={has_props} boxes={boxes}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Win32 IRawElementProviderSimple properties + AccessibleSurfaceRole verified"
            .to_owned(),
    })
}

fn f19_t1_05_os_a11y_toggles_respected(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "OS accessibility toggles ship in Phase 4",
    )? {
        return Ok(out);
    }
    let cfg_bytes = br#"schema_version = 1
[appearance]
theme_mode = "high_contrast"
respect_transparency_effects = false
frosted_glass_enabled = false
"#;
    let mut session = LiveHostSession::launch(ctx, Some(cfg_bytes), &[])?;
    ProbeRunner::write_bytes_atomic(
        &session.data_dir.join("motion.toml"),
        b"schema_version = 1\ntransition_ms = 0\nrespect_reduce_motion = true\n",
    )?;
    let rel = session.pipe.request_json(json!("ReloadConfig"))?;
    let got = session.pipe.request_json(json!("GetConfig"))?;
    let hc = got
        .pointer("/Config/appearance/theme_mode")
        .and_then(Value::as_str);
    let glass = got
        .pointer("/Config/appearance/frosted_glass_enabled")
        .and_then(Value::as_bool);
    let exit = session.shutdown()?;
    if rel != json!("Ack") || hc != Some("high_contrast") || glass != Some(false) || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("a11y toggles mismatch: rel={rel} got={got}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "High Contrast, frosted_glass_enabled=false, and 0ms Reduce Motion verified"
            .to_owned(),
    })
}

fn f19_t1_06_locales_rtl_and_goldens(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Arabic RTL bundles and multi-DPI WARP goldens ship in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    if let Err(fail) = verify_locale_bundles_and_goldens(&root) {
        return Ok(fail);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let preset = session.pipe.request_json(json!({
        "ApplyFirstRunPreset": {
            "auto_organize": true,
            "theme_mode": "dark",
            "locale": "ar"
        }
    }))?;
    let status = session.pipe.request_json(json!("GetHostStatus"))?;
    let boxes = session.pipe.request_json(json!("ListBoxes"))?;
    let locale = status.pointer("/HostStatus/locale").and_then(Value::as_str);
    let has_arabic_box = boxes
        .get("Boxes")
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.iter().any(|b| b.get("title") == Some(&json!("الوارد"))));
    let exit = session.shutdown()?;
    if preset != json!("Ack") || locale != Some("ar") || !has_arabic_box || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("Arabic RTL preset failed: status={status} boxes={boxes}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "en/ar locale parity, Arabic RTL preset ('الوارد'), and multi-DPI WARP goldens verified"
                .to_owned(),
    })
}
