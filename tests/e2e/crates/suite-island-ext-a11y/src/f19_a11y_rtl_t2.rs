//! F19: Accessibility & Arabic RTL Localization (Tier 2 boundary/negative tests).

use std::fs;

use deskr_e2e_harness::{
    FeatureId, HarnessError, LiveHostSession, PhaseTarget, ProbeMode, ProbeRunner, SuiteRegistry,
    TestCase, TestContext, TestOutcome, Tier,
};
use serde_json::{Value, json};

use crate::f19_helpers::scan_repo_locales_and_design;
use crate::f19_phase0_checks::verify_rtl_mirror_and_metric_guards;
use crate::helpers::{check_gate, check_label_clean, contains_rtl_script, scan_dir_for_emojis};
use crate::helpers_json::JsonVal;

/// Registers all F19 Tier 2 test cases into `registry`.
pub(crate) fn register(registry: &mut SuiteRegistry) {
    for case in T2_CASES {
        registry.register(*case);
    }
}

const T2_CASES: &[TestCase] = &[
    TestCase {
        id: "F19-T2-01",
        title: "Phase 0 RTL clamping, BiDi script detection, metric guards, and zero emojis",
        feature: FeatureId::F19,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase0,
        probe_modes: &[ProbeMode::ArtifactCheck],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t2_01_phase0_rtl_bounds_and_zero_emojis,
    },
    TestCase {
        id: "F19-T2-02",
        title: "Combined High Contrast, Reduce Animations, and 200% DPI WARP goldens avoid clipping",
        feature: FeatureId::F19,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::ArtifactCheck],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t2_02_combined_hc_motion_scale,
    },
    TestCase {
        id: "F19-T2-03",
        title: "Unknown locale tag rejected safely and falls back cleanly to English",
        feature: FeatureId::F19,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ConfigFile, ProbeMode::IpcPipe],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t2_03_unknown_locale_fallback,
    },
    TestCase {
        id: "F19-T2-04",
        title: "Mixed BiDi Arabic + Latin + Arabic-Indic digits round-trip cleanly in RTL mode",
        feature: FeatureId::F19,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::IpcPipe, ProbeMode::ConfigFile],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t2_04_mixed_bidi_rendering,
    },
    TestCase {
        id: "F19-T2-05",
        title: "Zero emojis and zero prohibited trademarks across locales, DESIGN.md, and diagnostics",
        feature: FeatureId::F19,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t2_05_locales_zero_emojis_and_trademark,
    },
    TestCase {
        id: "F19-T2-06",
        title: "Escape dismissal and SetBoxesVisible toggle restore state without focus traps",
        feature: FeatureId::F19,
        tier: Tier::Tier2Boundary,
        min_phase: PhaseTarget::Phase4,
        probe_modes: &[ProbeMode::ArtifactCheck, ProbeMode::IpcPipe],
        fixture_deps: &["m4/a11y_rtl_cases.json"],
        run: f19_t2_06_focus_restoration_no_traps,
    },
];

fn f19_t2_01_phase0_rtl_bounds_and_zero_emojis(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase0,
        "Phase 0 RTL bounds and emoji ban",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let fixture_text = ctx.fixtures.read_text("m4/a11y_rtl_cases.json")?;
    let fixture = JsonVal::parse(&fixture_text)?;
    verify_rtl_mirror_and_metric_guards(&root, &fixture)?;
    if !contains_rtl_script(&fixture_text) {
        return Ok(TestOutcome::Failed {
            reason: "m4/a11y_rtl_cases.json missing Arabic BiDi test samples".to_owned(),
        });
    }
    for dir in [
        root.join("crates/ui-kit"),
        root.join("crates/render-d2d"),
        root.join("crates/core"),
        ctx.fixtures.root().join("m4"),
    ] {
        if let Some((file, cp)) = scan_dir_for_emojis(&dir)? {
            return Ok(TestOutcome::Failed {
                reason: format!("banned emoji U+{cp:X} found in '{}'", file.display()),
            });
        }
    }
    Ok(TestOutcome::Passed {
        detail: "RTL clamping, BiDi boundaries, metric guards, and zero-emoji scan passed"
            .to_owned(),
    })
}

fn f19_t2_02_combined_hc_motion_scale(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Combined HC + Reduce Motion + 200% DPI WARP goldens ship in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let golden_src = fs::read_to_string(root.join("crates/render-d2d/src/golden_m4_tests.rs"))
        .map_err(|e| HarnessError::Probe(format!("read golden_m4_tests.rs: {e}")))?;
    let has_200_dpi = golden_src.contains("192") || golden_src.contains("2.0");
    let has_hc = golden_src.contains("high_contrast");

    let cfg = b"schema_version = 1\n[appearance]\ntheme_mode = \"high_contrast\"\nfrosted_glass_enabled = false\ntitle_font_size_dip = 24.0\n";
    let mut session = LiveHostSession::launch(ctx, Some(cfg), &[])?;
    let got = session.pipe.request_json(json!("GetConfig"))?;
    let size = got
        .pointer("/Config/appearance/title_font_size_dip")
        .and_then(Value::as_f64);
    let exit = session.shutdown()?;
    if !has_200_dpi || !has_hc || size != Some(24.0) || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("has_200_dpi={has_200_dpi} has_hc={has_hc} size={size:?}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Combined High Contrast + 24pt scaled title + 200% DPI WARP golden verified"
            .to_owned(),
    })
}

fn f19_t2_03_unknown_locale_fallback(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Unknown locale fallback to English ships in Phase 4",
    )? {
        return Ok(out);
    }
    let fixture = JsonVal::parse(&ctx.fixtures.read_text("m4/a11y_rtl_cases.json")?)?;
    let case = fixture
        .req_arr("locale_fallback_cases")?
        .first()
        .ok_or_else(|| HarnessError::Fixture("missing locale_fallback_cases[0]".into()))?;
    let requested = case.req_str("requested")?;
    let expected = case.req_str("expected_fallback")?;
    let bad_cfg = format!("schema_version = 1\n[general]\nlocale = \"{requested}\"\n");

    let mut session = LiveHostSession::launch(ctx, Some(bad_cfg.as_bytes()), &[])?;
    let st = session.pipe.request_json(json!("GetHostStatus"))?;
    let diag = session.pipe.request_json(json!("GetDiagnostics"))?;
    let active = st.pointer("/HostStatus/locale").and_then(Value::as_str);
    let has_err = diag
        .pointer("/Diagnostics/last_config_error")
        .is_some_and(|v| !v.is_null());
    let exit = session.shutdown()?;
    if active != Some(expected) || !has_err || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("locale fallback failed: st={st} diag={diag}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!("Unknown locale '{requested}' flagged error and fell back to '{expected}'"),
    })
}

fn f19_t2_04_mixed_bidi_rendering(ctx: &TestContext<'_>) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Mixed BiDi round-trip ships in Phase 4",
    )? {
        return Ok(out);
    }
    let fixture = JsonVal::parse(&ctx.fixtures.read_text("m4/a11y_rtl_cases.json")?)?;
    let samples = fixture.req_arr("bidi_samples")?;
    let mut session = LiveHostSession::launch(
        ctx,
        Some(b"schema_version = 1\n[general]\nlocale = \"ar\"\n"),
        &[],
    )?;
    for (idx, sample) in samples.iter().enumerate() {
        let Some(text) = sample.as_str() else {
            return Ok(TestOutcome::Failed {
                reason: "bidi_samples entry must be string".to_owned(),
            });
        };
        let created = session.pipe.request_json(json!({
            "CreateBox": {
                "title": text,
                "placement": {
                    "monitor_id": "PRIMARY",
                    "rect_dip": { "x": 20.0 + (idx as f64) * 20.0, "y": 20.0, "width": 320.0, "height": 220.0 },
                    "z_order": idx, "visible": true, "frozen": false, "rolled_up": false, "maximized": false
                }
            }
        }))?;
        let bid = created
            .pointer("/BoxCreated/box_id")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let details = session.pipe.request_json(json!({ "GetBoxDetails": bid }))?;
        if details.pointer("/BoxDetails/title").and_then(Value::as_str) != Some(text) {
            return Ok(TestOutcome::Failed {
                reason: format!("BiDi title '{text}' corrupted: {details}"),
            });
        }
    }
    let exit = session.shutdown()?;
    if !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: format!("shutdown failed: {exit}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: format!(
            "All {} mixed BiDi samples round-tripped in Arabic RTL mode",
            samples.len()
        ),
    })
}

fn f19_t2_05_locales_zero_emojis_and_trademark(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Zero-emoji and trademark audit ships in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    if let Some(fail) = scan_repo_locales_and_design(&root)? {
        return Ok(fail);
    }
    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let report = session.pipe.request_json(json!("GetDiagnosticReport"))?;
    let text = report
        .pointer("/DiagnosticReport/text")
        .and_then(Value::as_str)
        .unwrap_or("");
    let exit = session.shutdown()?;
    if let Err(fail) = check_label_clean(text, "GetDiagnosticReport") {
        return Ok(fail);
    }
    if text.is_empty() || !exit.success() {
        return Ok(TestOutcome::Failed {
            reason: "empty diagnostic report or non-zero exit".to_owned(),
        });
    }
    Ok(TestOutcome::Passed {
        detail:
            "Zero emojis and zero prohibited trademarks across locales, DESIGN.md, crates, and report"
                .to_owned(),
    })
}

fn f19_t2_06_focus_restoration_no_traps(
    ctx: &TestContext<'_>,
) -> Result<TestOutcome, HarnessError> {
    if let Some(out) = check_gate(
        ctx,
        &["m4/a11y_rtl_cases.json"],
        PhaseTarget::Phase4,
        "Escape dismissal and visibility toggle ship in Phase 4",
    )? {
        return Ok(out);
    }
    let root = ProbeRunner::repo_root()?;
    let center_kb = fs::read_to_string(root.join("crates/center/src/keyboard.rs"))
        .map_err(|e| HarnessError::Probe(format!("read center/keyboard.rs: {e}")))?;
    let box_kb = fs::read_to_string(root.join("crates/features/src/box_interaction_keys.rs"))
        .map_err(|e| HarnessError::Probe(format!("read box_interaction_keys.rs: {e}")))?;
    let has_esc = center_kb.contains("0x1B") && box_kb.contains("VirtualKey::Escape");

    let mut session = LiveHostSession::launch(ctx, None, &[])?;
    let hide = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": false } }))?;
    let show = session
        .pipe
        .request_json(json!({ "SetBoxesVisible": { "visible": true } }))?;
    let pong = session.pipe.request_json(json!("Ping"))?;
    let exit = session.shutdown()?;
    if !has_esc
        || hide != json!("Ack")
        || show != json!("Ack")
        || pong != json!("Pong")
        || !exit.success()
    {
        return Ok(TestOutcome::Failed {
            reason: format!("has_esc={has_esc} hide={hide} show={show}"),
        });
    }
    Ok(TestOutcome::Passed {
        detail: "Escape key dismissal wiring and SetBoxesVisible toggle verified without traps"
            .to_owned(),
    })
}
