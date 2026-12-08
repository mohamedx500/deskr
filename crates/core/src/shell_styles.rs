//! External build-aware Windows 11 XAML style profiles & 30-second 2-crash kill-switch state machine.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Monitoring window after attaching/applying XAML styles during which 2 restarts trip the kill-switch.
pub const XAML_CRASH_WINDOW: Duration = Duration::from_secs(30);
/// Number of shell process restarts within [`XAML_CRASH_WINDOW`] that trips `xaml_styler_safe_disabled`.
pub const XAML_CRASH_THRESHOLD: usize = 2;

/// Root schema of `assets/shell_styles/profiles.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellStyleProfiles {
    /// Schema format version (`1`).
    pub schema_version: u32,
    /// Build-gated Taskbar selector/style profiles.
    pub taskbar_profiles: Vec<ShellBuildProfile>,
    /// Build-gated Start Menu selector/style profiles.
    pub start_menu_profiles: Vec<ShellBuildProfile>,
}

/// One Windows build range profile inside `profiles.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellBuildProfile {
    /// Unique profile identifier (e.g. `win11_start_blended_flex_26300_plus`).
    pub id: String,
    /// Minimum inclusive Windows OS build number.
    pub min_build: u32,
    /// Optional maximum inclusive Windows OS build number (`None` = open-ended).
    pub max_build: Option<u32>,
    /// Presets genuinely verified for this Windows build range.
    pub presets: Vec<ShellPresetDef>,
}

/// One build-verified Taskbar or Start Menu preset entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellPresetDef {
    /// Canonical `snake_case` preset ID.
    pub id: String,
    /// English display title.
    pub name_en: String,
    /// Arabic display title.
    pub name_ar: String,
    /// English short description.
    pub desc_en: String,
    /// Arabic short description.
    pub desc_ar: String,
    /// Whether custom tint swatches apply to this preset.
    #[serde(default)]
    pub supports_custom_tint: bool,
    /// Whether the opacity slider applies to this preset.
    #[serde(default)]
    pub supports_custom_opacity: bool,
    /// Declarative XAML property rules (JSON values expanded via [`ShellTemplateParams`]).
    #[serde(default)]
    pub rules: Vec<ShellStyleRuleRaw>,
}

/// Selector targeting live XAML elements without hardcoding element names in Rust.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellElementSelector {
    /// Exact or suffix match on XAML `Type`.
    pub type_name: Option<String>,
    /// Exact match on XAML `x:Name`.
    pub name: Option<String>,
    /// Optional match on immediate parent `Type`.
    pub parent_type: Option<String>,
    /// Optional match on immediate parent `Name`.
    pub parent_name: Option<String>,
    /// Optional match requiring an ancestor with this `Name` or `Type` suffix.
    pub ancestor: Option<String>,
    /// Optional list of required ancestor `Type` suffixes or `Name`s (ALL must match).
    #[serde(default)]
    pub ancestor_types: Vec<String>,
    /// Optional list of forbidden self/ancestor `Type` suffixes or `Name`s (ANY rejects).
    #[serde(default)]
    pub excluded_ancestors: Vec<String>,
    /// Optional 0-based `ChildIndex` match.
    pub child_index: Option<u32>,
}

/// Raw declarative XAML rule from `profiles.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellStyleRuleRaw {
    /// Unique rule identifier for structured diagnostic warnings.
    pub id: String,
    /// Element selector matching live XAML visual tree nodes.
    pub selector: ShellElementSelector,
    /// Target XAML DependencyProperty name (e.g. `Fill`, `Background`, `Visibility`, `CornerRadius`).
    pub property: String,
    /// Raw JSON value specification containing optional `{{...}}` template tokens.
    pub value: Value,
}

/// Dynamic user parameters expanded into `profiles.json` brush/opacity placeholders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellTemplateParams {
    /// Effective Windows or Deskr accent RGB (`0x00RRGGBB`).
    pub accent_rgb: u32,
    /// Optional explicit user taskbar tint override (`0x00RRGGBB`).
    pub custom_tint_rgb: Option<u32>,
    /// User opacity slider (`0..=100`).
    pub opacity_pct: u8,
}

/// Loads `profiles.json`, preferring user-overridable `%LOCALAPPDATA%\deskr\assets\shell_styles\profiles.json`
/// before falling back to bundled `assets/shell_styles/profiles.json`.
#[must_use]
pub fn load_shell_style_profiles(
    data_dir: Option<&Path>,
    bundled_assets_dir: Option<&Path>,
) -> Option<ShellStyleProfiles> {
    let mut candidates = Vec::new();
    if let Some(d) = data_dir {
        candidates.push(d.join("assets").join("shell_styles").join("profiles.json"));
    }
    if let Some(b) = bundled_assets_dir {
        candidates.push(b.join("shell_styles").join("profiles.json"));
    }
    for path in candidates {
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(parsed) = serde_json::from_str::<ShellStyleProfiles>(&raw)
        {
            return Some(parsed);
        }
    }
    None
}

/// Selects the highest-`min_build` profile matching `os_build`.
#[must_use]
pub fn select_shell_profile(
    profiles: &[ShellBuildProfile],
    os_build: u32,
) -> Option<&ShellBuildProfile> {
    profiles
        .iter()
        .filter(|p| os_build >= p.min_build && p.max_build.is_none_or(|max| os_build <= max))
        .max_by_key(|p| p.min_build)
}

/// Expands all template tokens inside `preset`'s rules into concrete JSON rule payloads.
#[must_use]
pub fn expand_shell_preset_rules(
    preset: &ShellPresetDef,
    params: ShellTemplateParams,
) -> Vec<ShellStyleRuleRaw> {
    preset
        .rules
        .iter()
        .map(|r| ShellStyleRuleRaw {
            id: r.id.clone(),
            selector: r.selector.clone(),
            property: r.property.clone(),
            value: expand_json_value(&r.value, params),
        })
        .collect()
}

fn expand_json_value(v: &Value, p: ShellTemplateParams) -> Value {
    let t = f64::from(p.opacity_pct.min(100)) / 100.0;
    match v {
        Value::String(s) if s == "{{OPACITY_FLOAT}}" => serde_json::json!((t * 0.92).clamp(0.0, 0.95)),
        Value::String(s) if s == "{{OPACITY_FLOAT_SOFT}}" => serde_json::json!((t * 0.68).clamp(0.0, 0.78)),
        Value::String(s) if s == "{{OPACITY_LIQUID}}" => serde_json::json!((t * 0.44).clamp(0.0, 0.56)),
        Value::String(s) if s == "{{OPACITY_LUMINOSITY}}" => serde_json::json!((t * 0.85).clamp(0.0, 0.92)),
        Value::String(s) if s == "{{OPACITY_LUMINOSITY_SOFT}}" => serde_json::json!((t * 0.68).clamp(0.0, 0.78)),
        Value::String(s) if s == "{{OPACITY_LIQUID_LUMINOSITY}}" => serde_json::json!((t * 0.64).clamp(0.0, 0.72)),
        Value::String(s) if s == "{{OPACITY_BRUSH}}" => serde_json::json!(t.sqrt().clamp(0.0, 1.0)),
        Value::String(s) if s == "{{OPACITY_BRUSH_BLUR}}" => serde_json::json!(if t <= 0.0 { 0.0 } else { (0.88 + 0.12 * t.sqrt()).clamp(0.0, 1.0) }),
        Value::String(s) if s == "{{OPACITY_BRUSH_SOFT}}" => serde_json::json!((t.sqrt() * 0.92).clamp(0.0, 0.92)),
        Value::String(s) => Value::String(expand_str_tokens(s, p)),
        Value::Array(arr) => Value::Array(arr.iter().map(|x| expand_json_value(x, p)).collect()),
        Value::Object(map) => {
            let mut m = serde_json::Map::new();
            for (k, val) in map {
                m.insert(k.clone(), expand_json_value(val, p));
            }
            Value::Object(m)
        }
        other => other.clone(),
    }
}

fn relative_luminance_rgb(rgb: u32) -> f64 {
    let r = f64::from((rgb >> 16) & 0xFF) / 255.0;
    let g = f64::from((rgb >> 8) & 0xFF) / 255.0;
    let b = f64::from(rgb & 0xFF) / 255.0;
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn theme_for_rgb(rgb: u32) -> &'static str {
    if relative_luminance_rgb(rgb) > 0.55 {
        "Light"
    } else {
        "Dark"
    }
}

fn stroke_for_rgb(rgb: u32) -> &'static str {
    if relative_luminance_rgb(rgb) > 0.55 {
        "#38101828"
    } else {
        "#3CFFFFFF"
    }
}

fn plate_color_for_rgb(rgb: u32, slot: u8) -> &'static str {
    let light = relative_luminance_rgb(rgb) > 0.55;
    match (light, slot) {
        (false, 0) => "#28FFFFFF",
        (false, 1) => "#3DFFFFFF",
        (false, 2) => "#14FFFFFF",
        (false, _) => "#1EFFFFFF",
        (true, 0) => "#240F172A",
        (true, 1) => "#330F172A",
        (true, 2) => "#120F172A",
        (true, _) => "#1A0F172A",
    }
}

fn eff_rgb(p: ShellTemplateParams, fb: &str) -> u32 {
    p.custom_tint_rgb
        .unwrap_or_else(|| u32::from_str_radix(fb, 16).unwrap_or(0x181C26))
        & 0x00FF_FFFF
}

fn expand_str_tokens(s: &str, p: ShellTemplateParams) -> String {
    let eff_accent = p.custom_tint_rgb.unwrap_or(p.accent_rgb) & 0x00FF_FFFF;
    let accent_hex = format!("{:06X}", p.accent_rgb & 0x00FF_FFFF);
    let tint_hex = format!("{eff_accent:06X}");
    let pct = u32::from(p.opacity_pct.min(100));
    let op_byte = ((pct * 255 + 50) / 100).min(255) as u8;
    let op_soft = ((pct * 215 + 50) / 100).min(215) as u8;
    let op_liquid = ((pct * 182 + 50) / 100).min(182) as u8;

    let mut out = s
        .replace("{{ACCENT_RGB}}", &accent_hex)
        .replace("{{TINT_RGB}}", &tint_hex)
        .replace("{{OPACITY_HEX}}", &format!("{op_byte:02X}"))
        .replace("{{OPACITY_HEX_SOFT}}", &format!("{op_soft:02X}"))
        .replace("{{OPACITY_HEX_LIQUID}}", &format!("{op_liquid:02X}"))
        .replace("{{THEME_ACCENT}}", theme_for_rgb(eff_accent))
        .replace("{{STROKE_ACCENT}}", stroke_for_rgb(eff_accent));

    replace_hex_token(&mut out, "{{TINT_OR_", |fb| {
        p.custom_tint_rgb
            .map(|rgb| format!("{:06X}", rgb & 0x00FF_FFFF))
            .unwrap_or_else(|| fb.to_owned())
    });
    replace_hex_token(&mut out, "{{THEME_OR_", |fb| {
        theme_for_rgb(eff_rgb(p, fb)).to_owned()
    });
    replace_hex_token(&mut out, "{{STROKE_OR_", |fb| {
        stroke_for_rgb(eff_rgb(p, fb)).to_owned()
    });
    for (prefix, slot) in [
        ("{{PLATE_ACT_BG_OR_", 0u8),
        ("{{PLATE_ACT_BRD_OR_", 1u8),
        ("{{PLATE_RUN_BG_OR_", 2u8),
        ("{{PLATE_RUN_BRD_OR_", 3u8),
    ] {
        replace_hex_token(&mut out, prefix, |fb| {
            plate_color_for_rgb(eff_rgb(p, fb), slot).to_owned()
        });
    }
    out
}

fn replace_hex_token(out: &mut String, prefix: &str, f: impl Fn(&str) -> String) {
    while let Some(start) = out.find(prefix) {
        let rest = &out[start + prefix.len()..];
        let Some(end) = rest.find("}}") else { break };
        let repl = f(&rest[..end]);
        out.replace_range(start..start + prefix.len() + end + 2, &repl);
    }
}

/// Builds the 3 declarative GPU-composited `StartFolderModal` morph animation rules
/// (folder backdrop card, folder tile content, and light-dismiss scrim).
#[must_use]
pub fn start_menu_folder_morph_rules() -> Vec<ShellStyleRuleRaw> {
    let anc = vec!["StartMenu.FolderModal".to_owned()];
    let card_anim = serde_json::json!({
        "kind": "folder_morph_animation",
        "open_scale": 0.78, "close_scale": 0.84, "offset_y": 16.0,
        "damping_ratio": 0.78, "period_ms": 48, "fade_ms": 210, "scrim_only": false
    });
    let scrim_anim = serde_json::json!({ "kind": "folder_morph_animation", "fade_ms": 190, "scrim_only": true });
    let mk = |id: &str, sel: ShellElementSelector, val: Value| ShellStyleRuleRaw {
        id: id.to_owned(), selector: sel, property: "FolderMorph".to_owned(), value: val,
    };
    vec![
        mk("sm_folder_morph_card", ShellElementSelector {
            type_name: Some("Border".to_owned()), parent_name: Some("Root".to_owned()),
            ancestor_types: anc.clone(), child_index: Some(1), ..Default::default()
        }, card_anim.clone()),
        mk("sm_folder_morph_content", ShellElementSelector {
            type_name: Some("ContentControl".to_owned()), name: Some("ContentControl".to_owned()),
            parent_name: Some("Root".to_owned()), ancestor_types: anc.clone(), ..Default::default()
        }, card_anim),
        mk("sm_folder_morph_scrim", ShellElementSelector {
            type_name: Some("Rectangle".to_owned()), name: Some("LightDismissLayer".to_owned()),
            ancestor_types: anc, ..Default::default()
        }, scrim_anim),
    ]
}

/// Parses a Windows build string such as `"10.0.26300.9711"`, `"Windows Build 26300.9711"`, or `"26300"` into `26300`.
#[must_use]
pub fn parse_windows_build_number(os_build: &str) -> u32 {
    let trimmed = os_build.trim();
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() >= 3
        && let Ok(b) = parts[2].parse::<u32>()
    {
        return b;
    }
    for token in trimmed.split(|c: char| !c.is_ascii_digit()) {
        if let Ok(n) = token.parse::<u32>()
            && n >= 10_000
        {
            return n;
        }
    }
    parts
        .first()
        .and_then(|p| p.parse::<u32>().ok())
        .unwrap_or(22621)
}

/// Pure 30-second 2-crash kill-switch monitoring `explorer.exe` and `StartMenuExperienceHost.exe`.
#[derive(Debug, Default, Clone)]
pub struct XamlCrashCircuitBreaker {
    last_mutation_mono: Option<Duration>,
    recent_restarts: Vec<(String, Duration)>,
}

impl XamlCrashCircuitBreaker {
    /// Marks the start of a 30-second stability observation window after attach or style apply.
    pub fn mark_active_mutation(&mut self, now_mono: Duration) {
        self.last_mutation_mono = Some(now_mono);
    }

    /// Records an unexpected exit/restart of `process_name`; returns `Some(reason)` when the
    /// 2-restarts-in-30s kill-switch trips.
    pub fn record_restart(&mut self, process_name: &str, now_mono: Duration) -> Option<String> {
        let window_start = now_mono.saturating_sub(XAML_CRASH_WINDOW);
        self.recent_restarts.retain(|(_, ts)| *ts >= window_start);
        let within_post_attach = self
            .last_mutation_mono
            .is_some_and(|t| now_mono.saturating_sub(t) <= XAML_CRASH_WINDOW);
        if !within_post_attach {
            return None;
        }
        self.recent_restarts
            .push((process_name.to_owned(), now_mono));
        if self.recent_restarts.len() >= XAML_CRASH_THRESHOLD {
            self.recent_restarts.clear();
            return Some(format!(
                "Shell process '{process_name}' restarted twice within 30s after XAML styling; auto-reverted to Initial Setting."
            ));
        }
        None
    }

    /// Clears recorded restart history after the user manually re-enables XAML styling.
    pub fn reset(&mut self) {
        self.last_mutation_mono = None;
        self.recent_restarts.clear();
    }
}

#[cfg(test)]
#[path = "shell_styles_tests.rs"]
mod tests;
