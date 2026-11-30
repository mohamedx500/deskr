//! Shared locale, WARP golden, UIA, and RTL verification helpers for F19 Phase 4 tests.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use deskr_e2e_harness::{HarnessError, TestOutcome};

use crate::helpers::{
    contains_rtl_script, scan_dir_for_emojis, scan_dir_for_phrase_ci, scan_file_for_emojis,
    scan_file_for_phrase_ci,
};

/// Verifies `locales/en.toml` & `locales/ar.toml` parity, zero `!`, Arabic script, and WARP goldens.
pub(crate) fn verify_locale_bundles_and_goldens(root: &Path) -> Result<(), TestOutcome> {
    let en_path = root.join("locales/en.toml");
    let ar_path = root.join("locales/ar.toml");
    if !en_path.is_file() || !ar_path.is_file() {
        return Err(TestOutcome::Failed {
            reason: "locales/ missing en.toml or ar.toml localization bundle".to_owned(),
        });
    }
    let en_txt = fs::read_to_string(&en_path).unwrap_or_default();
    let ar_txt = fs::read_to_string(&ar_path).unwrap_or_default();
    if en_txt.contains('!') || ar_txt.contains('!') {
        return Err(TestOutcome::Failed {
            reason: "exclamation mark '!' found inside locales/*.toml".to_owned(),
        });
    }
    let en_keys = extract_bundle_keys(&en_txt);
    let ar_keys = extract_bundle_keys(&ar_txt);
    if en_keys.len() < 100 || en_keys != ar_keys || !contains_rtl_script(&ar_txt) {
        return Err(TestOutcome::Failed {
            reason: format!(
                "en/ar bundle parity or Arabic RTL script check failed (en={}, ar={})",
                en_keys.len(),
                ar_keys.len()
            ),
        });
    }
    let golden_rs = root.join("crates/render-d2d/src/golden_m4_tests.rs");
    let shots_dir = root.join("docs/screenshots");
    let png_count = fs::read_dir(&shots_dir)
        .map(|it| {
            it.flatten()
                .filter(|e| e.path().extension().is_some_and(|ext| ext == "png"))
                .count()
        })
        .unwrap_or(0);
    if !golden_rs.is_file() || png_count < 3 {
        return Err(TestOutcome::Failed {
            reason: format!(
                "missing WARP golden suite or docs/screenshots PNGs (found {png_count})"
            ),
        });
    }
    Ok(())
}

fn extract_bundle_keys(raw: &str) -> BTreeSet<String> {
    let mut section = String::new();
    let mut out = BTreeSet::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            section = t[1..t.len() - 1].trim().to_owned();
            continue;
        }
        if let Some((k, _)) = t.split_once('=') {
            let key = k.trim().trim_matches('"');
            out.insert(format!("{section}.{key}"));
        }
    }
    out
}

/// Scans `locales/`, `docs/DESIGN.md`, and `crates/` for zero emojis and zero banned trademarks.
pub(crate) fn scan_repo_locales_and_design(
    root: &Path,
) -> Result<Option<TestOutcome>, HarnessError> {
    let locales = root.join("locales");
    let design_doc = root.join("docs/DESIGN.md");
    if !locales.is_dir() || !design_doc.is_file() {
        return Ok(Some(TestOutcome::Failed {
            reason: "missing locales/ or docs/DESIGN.md".to_owned(),
        }));
    }
    if let Some((file, cp)) = scan_dir_for_emojis(&locales)? {
        return Ok(Some(TestOutcome::Failed {
            reason: format!("banned emoji U+{cp:X} in '{}'", file.display()),
        }));
    }
    if let Some(cp) = scan_file_for_emojis(&design_doc)? {
        return Ok(Some(TestOutcome::Failed {
            reason: format!("banned emoji U+{cp:X} in docs/DESIGN.md"),
        }));
    }
    let phrase = ["dynamic", "island"].join(" ");
    if scan_dir_for_phrase_ci(&locales, &phrase)?.is_some()
        || scan_file_for_phrase_ci(&design_doc, &phrase)?
        || scan_dir_for_phrase_ci(&root.join("crates"), &phrase)?.is_some()
    {
        return Ok(Some(TestOutcome::Failed {
            reason: "prohibited trademark found in locales/, docs/DESIGN.md, or crates/".to_owned(),
        }));
    }
    Ok(None)
}
