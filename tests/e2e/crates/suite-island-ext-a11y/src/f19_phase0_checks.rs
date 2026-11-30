//! Phase 0 static/token/RTL baseline checks and fixture cross-validation for F19.

use std::fs;
use std::path::Path;

use deskr_e2e_harness::HarnessError;

use crate::helpers::{
    composite_over, contains_rtl_script, extract_theme_colors, mirror_rect_x, wcag_contrast_ratio,
};
use crate::helpers_json::JsonVal;

fn rgb_triplet(rgba: [u8; 4]) -> [u8; 3] {
    [rgba[0], rgba[1], rgba[2]]
}

fn check_pair(
    label: &str,
    fg: [u8; 3],
    bg: [u8; 3],
    min_seen: &mut f64,
) -> Result<(), HarnessError> {
    let ratio = wcag_contrast_ratio(fg, bg);
    if ratio < 4.5 {
        return Err(HarnessError::Probe(format!(
            "{label} contrast {ratio:.2}:1 < 4.5:1"
        )));
    }
    if ratio < *min_seen {
        *min_seen = ratio;
    }
    Ok(())
}

/// Verifies raw and alpha-composited WCAG AA (`>= 4.5:1`) contrast for `theme` in `tokens.rs`.
pub(crate) fn verify_theme_contrast(tokens_src: &str, theme: &str) -> Result<f64, HarnessError> {
    let [surface, card, primary, secondary] = extract_theme_colors(tokens_src, theme)?;
    let mut min_seen = f64::MAX;
    for (label, fg, bg) in [
        ("raw text_primary/surface_bg", primary, surface),
        ("raw text_primary/card_bg", primary, card),
        ("raw text_secondary/surface_bg", secondary, surface),
        ("raw text_secondary/card_bg", secondary, card),
    ] {
        check_pair(
            &format!("{theme} {label}"),
            rgb_triplet(fg),
            rgb_triplet(bg),
            &mut min_seen,
        )?;
    }
    for (tag, backdrop) in [("black", [0, 0, 0]), ("white", [255, 255, 255])] {
        let surf_c = composite_over(surface, backdrop);
        let card_c = composite_over(card, surf_c);
        check_pair(
            &format!("{theme} composited({tag}) text_primary/surface_bg"),
            composite_over(primary, surf_c),
            surf_c,
            &mut min_seen,
        )?;
        check_pair(
            &format!("{theme} composited({tag}) text_primary/card_bg"),
            composite_over(primary, card_c),
            card_c,
            &mut min_seen,
        )?;
        check_pair(
            &format!("{theme} composited({tag}) text_secondary/surface_bg"),
            composite_over(secondary, surf_c),
            surf_c,
            &mut min_seen,
        )?;
        check_pair(
            &format!("{theme} composited({tag}) text_secondary/card_bg"),
            composite_over(secondary, card_c),
            card_c,
            &mut min_seen,
        )?;
    }
    Ok(min_seen)
}

fn parse_rgb_array(val: &JsonVal, field: &str) -> Result<[u8; 3], HarnessError> {
    let arr = val.req_arr(field)?;
    if arr.len() != 3 {
        return Err(HarnessError::Fixture(format!(
            "{field} must have 3 channels"
        )));
    }
    let mut out = [0u8; 3];
    for (idx, item) in arr.iter().enumerate() {
        let n = item
            .as_u64()
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| HarnessError::Fixture(format!("{field}[{idx}] invalid u8")))?;
        out[idx] = n;
    }
    Ok(out)
}

/// Cross-checks every `contrast_pairs` entry in `m4/a11y_rtl_cases.json` against `tokens.rs`.
pub(crate) fn verify_fixture_contrast_pairs(
    tokens_src: &str,
    fixture: &JsonVal,
) -> Result<(), HarnessError> {
    let pairs = fixture.req_arr("contrast_pairs")?;
    if pairs.is_empty() {
        return Err(HarnessError::Fixture("contrast_pairs empty".to_owned()));
    }
    for entry in pairs {
        let theme = entry.req_str("theme")?;
        let pair_name = entry.req_str("pair")?;
        let fg = parse_rgb_array(entry, "fg")?;
        let bg = parse_rgb_array(entry, "bg")?;
        let min_ratio = entry.req_f64("min_ratio")?;
        let [surface, card, primary, secondary] = extract_theme_colors(tokens_src, theme)?;
        let (exp_fg, exp_bg) = match pair_name {
            "text_primary_on_surface_bg" => (rgb_triplet(primary), rgb_triplet(surface)),
            "text_secondary_on_surface_bg" => (rgb_triplet(secondary), rgb_triplet(surface)),
            "text_secondary_on_card_bg" => (rgb_triplet(secondary), rgb_triplet(card)),
            other => {
                return Err(HarnessError::Fixture(format!(
                    "unknown contrast pair '{other}'"
                )));
            }
        };
        if fg != exp_fg || bg != exp_bg || wcag_contrast_ratio(fg, bg) < min_ratio {
            return Err(HarnessError::Probe(format!(
                "fixture pair {theme}/{pair_name} mismatch with tokens.rs"
            )));
        }
    }
    Ok(())
}

/// Verifies Phase 0 English/Arabic locale metadata, DirectWrite RTL wiring, and `a11y_rtl_cases.json`.
pub(crate) fn verify_phase0_rtl_sources(
    root: &Path,
    fixture: &JsonVal,
) -> Result<(), HarnessError> {
    let cargo_raw = fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| HarnessError::Probe(format!("read root Cargo.toml: {e}")))?;
    let cargo_val = deskr_e2e_harness::ProbeRunner::parse_toml_value(&cargo_raw)?;
    let meta = cargo_val
        .get("workspace")
        .and_then(|w| w.get("metadata"))
        .and_then(|m| m.get("deskr"))
        .ok_or_else(|| {
            HarnessError::Probe("Cargo.toml missing workspace.metadata.deskr".to_owned())
        })?;
    let fallbacks = fixture.req_arr("locale_fallback_cases")?;
    let expected_fallback = fallbacks
        .first()
        .ok_or_else(|| HarnessError::Fixture("missing locale_fallback_cases[0]".into()))?
        .req_str("expected_fallback")?;
    if meta.get("default_locale").and_then(|v| v.as_str()) != Some(expected_fallback)
        || meta.get("first_translation").and_then(|v| v.as_str()) != Some("ar")
    {
        return Err(HarnessError::Probe(
            "Cargo.toml metadata mismatch against fixture expected_fallback/first_translation"
                .to_owned(),
        ));
    }
    let text_rs = fs::read_to_string(root.join("crates/ui-kit/src/text.rs"))
        .map_err(|e| HarnessError::Probe(format!("read ui-kit/src/text.rs: {e}")))?;
    let d2d_text = fs::read_to_string(root.join("crates/render-d2d/src/text.rs"))
        .map_err(|e| HarnessError::Probe(format!("read render-d2d/src/text.rs: {e}")))?;
    let spike = fs::read_to_string(root.join("crates/app/examples/s2_spike/scene_fixture.rs"))
        .map_err(|e| HarnessError::Probe(format!("read s2_spike/scene_fixture.rs: {e}")))?;
    for sample in fixture.req_arr("bidi_samples")? {
        let s = sample
            .as_str()
            .ok_or_else(|| HarnessError::Fixture("bidi_samples entry not string".into()))?;
        if !spike.contains(s) {
            return Err(HarnessError::Probe(format!(
                "s2_spike/scene_fixture.rs missing fixture bidi sample '{s}'"
            )));
        }
    }
    if !text_rs.contains("locale: \"en-US\"")
        || !d2d_text.contains("DWRITE_READING_DIRECTION_RIGHT_TO_LEFT")
        || !d2d_text.contains("SetLocaleName")
    {
        return Err(HarnessError::Probe(
            "missing Phase 0 DirectWrite RTL/locale wiring".to_owned(),
        ));
    }
    Ok(())
}

/// Verifies `mirror_rect_x` and `contains_rtl_script` against all `a11y_rtl_cases.json` entries.
pub(crate) fn verify_rtl_mirror_and_metric_guards(
    root: &Path,
    fixture: &JsonVal,
) -> Result<(), HarnessError> {
    for case in fixture.req_arr("rtl_mirror_cases")? {
        let cw = case.req_f64("container_width")? as f32;
        let x = case.req_f64("x")? as f32;
        let w = case.req_f64("width")? as f32;
        let expected = case.req_f64("expected_rtl_x")? as f32;
        if (mirror_rect_x(cw, x, w) - expected).abs() > 1e-4 {
            return Err(HarnessError::Probe(format!(
                "RTL mirror_rect_x({cw}, {x}, {w}) != {expected}"
            )));
        }
    }
    for sample in fixture.req_arr("bidi_samples")? {
        let text = sample
            .as_str()
            .ok_or_else(|| HarnessError::Fixture("bidi sample must be string".into()))?;
        let expect_rtl = !text.is_ascii();
        if contains_rtl_script(text) != expect_rtl {
            return Err(HarnessError::Probe(format!(
                "contains_rtl_script('{text}') expected {expect_rtl}"
            )));
        }
    }
    let geom = fs::read_to_string(root.join("crates/ui-kit/src/geometry.rs"))
        .map_err(|e| HarnessError::Probe(format!("read geometry.rs: {e}")))?;
    let text = fs::read_to_string(root.join("crates/ui-kit/src/text.rs"))
        .map_err(|e| HarnessError::Probe(format!("read ui-kit/src/text.rs: {e}")))?;
    let d2d = fs::read_to_string(root.join("crates/render-d2d/src/text.rs"))
        .map_err(|e| HarnessError::Probe(format!("read render-d2d/src/text.rs: {e}")))?;
    if !geom.contains(".max(0.0)")
        || !text.contains("contains_rtl_script")
        || !text.contains("0x0590..=0x08FF")
        || !d2d.contains("font_size <= 0.0")
    {
        return Err(HarnessError::Probe(
            "ui-kit RTL/mirror clamping or render-d2d font_size guard missing".to_owned(),
        ));
    }
    Ok(())
}

/// Resolves `MotionConfig` across `crates/core/src/model.rs` and `crates/core/src/motion.rs`
/// and verifies `transition_ms: 180`, `respect_reduce_motion: true`, and `MAX_TRANSITION_MS: u16 = 400`.
pub(crate) fn verify_motion_config_defaults(root: &Path) -> Result<(), HarnessError> {
    let model_src = fs::read_to_string(root.join("crates/core/src/model.rs"))
        .map_err(|e| HarnessError::Probe(format!("read model.rs: {e}")))?;
    let motion_path = root.join("crates/core/src/motion.rs");
    let reexported = model_src.contains("crate::motion::MotionConfig")
        || (!model_src.contains("struct MotionConfig")
            && model_src.contains("MotionConfig")
            && motion_path.is_file());
    let motion_src = if reexported {
        fs::read_to_string(&motion_path)
            .map_err(|e| HarnessError::Probe(format!("read motion.rs: {e}")))?
    } else {
        model_src
    };
    if !motion_src.contains("struct MotionConfig")
        || !motion_src.contains("transition_ms: 180")
        || !motion_src.contains("respect_reduce_motion: true")
    {
        return Err(HarnessError::Probe(
            "MotionConfig::default missing struct MotionConfig, 180ms, or respect_reduce_motion"
                .to_owned(),
        ));
    }
    if motion_src.contains("MAX_TRANSITION_MS")
        && !motion_src.contains("MAX_TRANSITION_MS: u16 = 400")
    {
        return Err(HarnessError::Probe(
            "MotionConfig MAX_TRANSITION_MS: u16 != 400".to_owned(),
        ));
    }
    Ok(())
}
