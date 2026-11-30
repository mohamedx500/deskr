//! Shared opaque-box sandbox, compliance, emoji/trademark, and WCAG/RTL helpers for Area D.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use deskr_e2e_harness::{
    CliOutput, HarnessError, PhaseTarget, ProbeRunner, TestContext, TestOutcome,
};

/// Default timeout for short-lived CLI invocations inside sandboxes.
pub(crate) const CLI_TIMEOUT: Duration = Duration::from_secs(10);

/// Validates `deps`, satisfies `--dry-run`, or gates on `min_phase`.
pub(crate) fn check_gate(
    ctx: &TestContext<'_>,
    deps: &[&str],
    min_phase: PhaseTarget,
    reason: &str,
) -> Result<Option<TestOutcome>, HarnessError> {
    for rel in deps {
        ctx.fixtures.validate_fixture(rel)?;
    }
    if ctx.dry_run {
        return Ok(Some(TestOutcome::Passed {
            detail: format!("dry-run validated {} fixture(s)", deps.len()),
        }));
    }
    Ok(ctx.target.gate_or_ok(min_phase, reason))
}

/// Stages `deskr.exe` beside `portable.flag` in the isolated sandbox.
pub(crate) fn stage_portable_exe(ctx: &TestContext<'_>) -> Result<PathBuf, HarnessError> {
    let exe = ctx.target.exe_path()?;
    let staged = ctx.sandbox.stage_binary(exe)?;
    ctx.sandbox.enable_portable_flag()?;
    Ok(staged)
}

/// Runs `deskr.exe` inside a `portable.flag`-isolated sandbox with `args`.
pub(crate) fn run_portable_cli(
    ctx: &TestContext<'_>,
    args: &[&str],
) -> Result<CliOutput, HarnessError> {
    let staged = stage_portable_exe(ctx)?;
    let env = ctx.sandbox.child_env_pairs(None);
    ProbeRunner::run_cli(&staged, args, &env, None, CLI_TIMEOUT)
}

/// Recursively collects all UTF-8 text/code files under `dir` (skipping binary media).
pub(crate) fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), HarnessError> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)
        .map_err(|e| HarnessError::Probe(format!("read_dir '{}': {e}", dir.display())))?
    {
        let path = entry
            .map_err(|e| HarnessError::Probe(format!("dir entry: {e}")))?
            .path();
        if path.is_dir() {
            collect_files(&path, out)?;
        } else if path.is_file() && ProbeRunner::is_utf8_doc_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// Returns true for emoji or presentation variation-selector codepoints banned by the spec.
pub(crate) const fn is_emoji_codepoint(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1F000..=0x1FAFF
            | 0x203C
            | 0x2049
            | 0x231A..=0x231B
            | 0x2328
            | 0x23CF
            | 0x23E9..=0x23FA
            | 0x24C2
            | 0x25AA..=0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FE
            | 0x2600..=0x27BF
            | 0x2934..=0x2935
            | 0x2B05..=0x2B07
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
            | 0xFE0E..=0xFE0F
    )
}

/// Scans a single UTF-8 file for banned emoji codepoints, returning the offending scalar if found.
pub(crate) fn scan_file_for_emojis(path: &Path) -> Result<Option<u32>, HarnessError> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(None);
    };
    Ok(text
        .chars()
        .find(|c| is_emoji_codepoint(*c))
        .map(|c| c as u32))
}

/// Scans all UTF-8 files in `dir` for banned emoji codepoints.
pub(crate) fn scan_dir_for_emojis(dir: &Path) -> Result<Option<(PathBuf, u32)>, HarnessError> {
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    for file in files {
        if let Some(cp) = scan_file_for_emojis(&file)? {
            return Ok(Some((file, cp)));
        }
    }
    Ok(None)
}

/// Scans a single UTF-8 file for a case-insensitive phrase.
pub(crate) fn scan_file_for_phrase_ci(
    path: &Path,
    phrase_lower: &str,
) -> Result<bool, HarnessError> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(false);
    };
    Ok(text.to_ascii_lowercase().contains(phrase_lower))
}

/// Scans all UTF-8 files in `dir` for a case-insensitive phrase.
pub(crate) fn scan_dir_for_phrase_ci(
    dir: &Path,
    phrase_lower: &str,
) -> Result<Option<PathBuf>, HarnessError> {
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    for file in files {
        if scan_file_for_phrase_ci(&file, phrase_lower)? {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

/// Checks a live label string for banned emojis and the prohibited Island trademark.
pub(crate) fn check_label_clean(text: &str, context: &str) -> Result<(), TestOutcome> {
    if let Some(ch) = text.chars().find(|c| is_emoji_codepoint(*c)) {
        return Err(TestOutcome::Failed {
            reason: format!("{context}: banned emoji U+{:X} in '{text}'", ch as u32),
        });
    }
    let banned_phrase = ["dynamic", "island"].join(" ");
    if text.to_ascii_lowercase().contains(&banned_phrase) {
        return Err(TestOutcome::Failed {
            reason: format!("{context}: prohibited trademark in '{text}'"),
        });
    }
    Ok(())
}

/// Computes WCAG 2.1 relative luminance contrast ratio between two sRGB triplets.
pub(crate) fn wcag_contrast_ratio(fg: [u8; 3], bg: [u8; 3]) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

/// Alpha-composites straight RGBA foreground `fg` over opaque RGB backdrop `bg`.
pub(crate) fn composite_over(fg: [u8; 4], bg: [u8; 3]) -> [u8; 3] {
    let a = u16::from(fg[3]);
    let inv = 255 - a;
    let blend =
        |f: u8, b: u8| -> u8 { ((u16::from(f) * a + u16::from(b) * inv + 127) / 255) as u8 };
    [
        blend(fg[0], bg[0]),
        blend(fg[1], bg[1]),
        blend(fg[2], bg[2]),
    ]
}

fn relative_luminance(rgb: [u8; 3]) -> f64 {
    0.2126 * channel_lum(rgb[0]) + 0.7152 * channel_lum(rgb[1]) + 0.0722 * channel_lum(rgb[2])
}

fn channel_lum(c: u8) -> f64 {
    let srgb = f64::from(c) / 255.0;
    if srgb <= 0.04045 {
        srgb / 12.92
    } else {
        ((srgb + 0.055) / 1.055).powf(2.4)
    }
}

/// Extracts `[surface_bg, card_bg, text_primary, text_secondary]` RGBA colors from `tokens.rs`.
pub(crate) fn extract_theme_colors(
    tokens_src: &str,
    fn_name: &str,
) -> Result<[[u8; 4]; 4], HarnessError> {
    let marker = format!("pub fn {fn_name}(");
    let start = tokens_src
        .find(&marker)
        .ok_or_else(|| HarnessError::Probe(format!("tokens.rs missing '{marker}'")))?;
    let body = &tokens_src[start..];
    let end = body.find("\n    }").unwrap_or(body.len());
    let block = &body[..end];
    Ok([
        parse_field_rgba(block, "surface_bg:")?,
        parse_field_rgba(block, "card_bg:")?,
        parse_field_rgba(block, "text_primary:")?,
        parse_field_rgba(block, "text_secondary:")?,
    ])
}

/// Strictly parses `Color::rgb(r, g, b)` or `Color::rgba(r, g, b, a)` with exact channel arity.
pub(crate) fn parse_field_rgba(block: &str, field: &str) -> Result<[u8; 4], HarnessError> {
    let pos = block
        .find(field)
        .ok_or_else(|| HarnessError::Probe(format!("missing field '{field}'")))?;
    let after = &block[pos + field.len()..];
    let open = after
        .find('(')
        .ok_or_else(|| HarnessError::Probe(format!("missing '(' for '{field}'")))?;
    let ctor = after[..open].trim();
    let close = after[open + 1..]
        .find(')')
        .ok_or_else(|| HarnessError::Probe(format!("missing ')' for '{field}'")))?;
    let args = &after[open + 1..open + 1 + close];
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    if ctor.ends_with("Color::rgb") && parts.len() != 3 {
        return Err(HarnessError::Probe(format!(
            "Color::rgb in '{field}' expected 3 channels, got {}",
            parts.len()
        )));
    }
    if ctor.ends_with("Color::rgba") && parts.len() != 4 {
        return Err(HarnessError::Probe(format!(
            "Color::rgba in '{field}' expected 4 channels, got {}",
            parts.len()
        )));
    }
    if parts.len() != 3 && parts.len() != 4 {
        return Err(HarnessError::Probe(format!(
            "color '{field}' expected 3 or 4 channels, got {}",
            parts.len()
        )));
    }
    let mut out = [255u8; 4];
    for (idx, part) in parts.iter().enumerate() {
        out[idx] = part
            .parse::<u8>()
            .map_err(|e| HarnessError::Probe(format!("invalid RGBA channel in '{field}': {e}")))?;
    }
    Ok(out)
}

/// Mirrors an X coordinate inside `container_width` for RTL layouts, clamped at `0.0`.
pub(crate) fn mirror_rect_x(container_width: f32, x: f32, width: f32) -> f32 {
    (container_width - (x + width)).max(0.0)
}

/// Checks whether `text` contains Arabic/Hebrew/Syriac RTL script codepoints.
pub(crate) fn contains_rtl_script(text: &str) -> bool {
    text.chars().any(|ch| {
        let cp = ch as u32;
        (0x0590..=0x08FF).contains(&cp)
            || (0xFB50..=0xFDFF).contains(&cp)
            || (0xFE70..=0xFEFF).contains(&cp)
    })
}
