//! External build-aware `assets/shell_styles/profiles.json` loader & template expander.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::protocol::{ElementSelector, PropertyValueSpec, XamlStyleRule};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ShellStyleProfilesFile {
    pub schema_version: u32,
    pub taskbar_profiles: Vec<BuildProfile>,
    pub start_menu_profiles: Vec<BuildProfile>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuildProfile {
    pub id: String,
    pub min_build: u32,
    pub max_build: Option<u32>,
    pub presets: Vec<PresetDefinition>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PresetDefinition {
    pub id: String,
    pub name_en: String,
    pub name_ar: String,
    pub desc_en: String,
    pub desc_ar: String,
    #[serde(default)]
    pub supports_custom_tint: bool,
    #[serde(default)]
    pub supports_custom_opacity: bool,
    #[serde(default)]
    pub rules: Vec<RawRuleDef>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RawRuleDef {
    pub id: String,
    pub selector: ElementSelector,
    pub property: String,
    pub value: serde_json::Value,
}

/// Template parameters expanded into concrete XAML colors & opacities.
#[derive(Debug, Clone, Copy)]
pub struct StyleTemplateParams {
    pub accent_rgb: u32,
    pub custom_tint_rgb: Option<u32>,
    pub opacity_pct: u8,
}

impl Default for StyleTemplateParams {
    fn default() -> Self {
        Self {
            accent_rgb: 0x0078D4,
            custom_tint_rgb: None,
            opacity_pct: 82,
        }
    }
}

pub fn load_profiles_file(path: &Path) -> Result<ShellStyleProfilesFile, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

pub fn select_profile_for_build(profiles: &[BuildProfile], build: u32) -> Option<&BuildProfile> {
    profiles
        .iter()
        .filter(|p| build >= p.min_build && p.max_build.is_none_or(|max| build <= max))
        .max_by_key(|p| p.min_build)
}

pub fn resolve_preset_rules(
    profile: &BuildProfile,
    preset_id: &str,
    params: StyleTemplateParams,
) -> Result<Vec<XamlStyleRule>, String> {
    let preset = profile
        .presets
        .iter()
        .find(|p| p.id == preset_id)
        .ok_or_else(|| format!("preset '{preset_id}' not found in profile '{}'", profile.id))?;
    let mut out = Vec::with_capacity(preset.rules.len());
    for raw in &preset.rules {
        let expanded = expand_json_value(&raw.value, params);
        let value: PropertyValueSpec = serde_json::from_value(expanded)
            .map_err(|e| format!("rule '{}' value parse error: {e}", raw.id))?;
        out.push(XamlStyleRule {
            id: raw.id.clone(),
            selector: raw.selector.clone(),
            property: raw.property.clone(),
            value,
        });
    }
    Ok(out)
}

fn expand_json_value(v: &serde_json::Value, p: StyleTemplateParams) -> serde_json::Value {
    match v {
        serde_json::Value::String(s) => {
            if s == "{{OPACITY_FLOAT}}" {
                let f = (f64::from(p.opacity_pct.clamp(15, 100)) / 100.0 * 0.92).clamp(0.15, 0.95);
                return serde_json::json!(f);
            }
            if s == "{{OPACITY_FLOAT_SOFT}}" {
                let f = (f64::from(p.opacity_pct.clamp(15, 100)) / 100.0 * 0.65).clamp(0.12, 0.78);
                return serde_json::json!(f);
            }
            serde_json::Value::String(expand_str_tokens(s, p))
        }
        serde_json::Value::Array(arr) => {
            serde_json::Value::Array(arr.iter().map(|x| expand_json_value(x, p)).collect())
        }
        serde_json::Value::Object(map) => {
            let mut m = serde_json::Map::new();
            for (k, val) in map {
                m.insert(k.clone(), expand_json_value(val, p));
            }
            serde_json::Value::Object(m)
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

fn expand_str_tokens(s: &str, p: StyleTemplateParams) -> String {
    let eff_accent = p.custom_tint_rgb.unwrap_or(p.accent_rgb) & 0x00FF_FFFF;
    let accent_hex = format!("{:06X}", p.accent_rgb & 0x00FF_FFFF);
    let tint_hex = format!("{eff_accent:06X}");
    let op_byte = ((u32::from(p.opacity_pct.clamp(15, 100)) * 255) / 100).min(255) as u8;
    let op_soft_byte = ((u32::from(p.opacity_pct.clamp(15, 100)) * 180) / 100).min(220) as u8;

    let mut out = s
        .replace("{{ACCENT_RGB}}", &accent_hex)
        .replace("{{TINT_RGB}}", &tint_hex)
        .replace("{{OPACITY_HEX}}", &format!("{op_byte:02X}"))
        .replace("{{OPACITY_HEX_SOFT}}", &format!("{op_soft_byte:02X}"))
        .replace("{{THEME_ACCENT}}", theme_for_rgb(eff_accent))
        .replace("{{STROKE_ACCENT}}", stroke_for_rgb(eff_accent));

    while let Some(start) = out.find("{{TINT_OR_") {
        let rest = &out[start + 10..];
        let Some(end) = rest.find("}}") else {
            break;
        };
        let fallback = &rest[..end];
        let replacement = p
            .custom_tint_rgb
            .map(|rgb| format!("{:06X}", rgb & 0x00FF_FFFF))
            .unwrap_or_else(|| fallback.to_owned());
        out.replace_range(start..start + 10 + end + 2, &replacement);
    }
    while let Some(start) = out.find("{{THEME_OR_") {
        let rest = &out[start + 11..];
        let Some(end) = rest.find("}}") else {
            break;
        };
        let fallback_rgb = u32::from_str_radix(&rest[..end], 16).unwrap_or(0x181C26);
        let eff = p.custom_tint_rgb.unwrap_or(fallback_rgb) & 0x00FF_FFFF;
        out.replace_range(start..start + 11 + end + 2, theme_for_rgb(eff));
    }
    while let Some(start) = out.find("{{STROKE_OR_") {
        let rest = &out[start + 12..];
        let Some(end) = rest.find("}}") else {
            break;
        };
        let fallback_rgb = u32::from_str_radix(&rest[..end], 16).unwrap_or(0x181C26);
        let eff = p.custom_tint_rgb.unwrap_or(fallback_rgb) & 0x00FF_FFFF;
        out.replace_range(start..start + 12 + end + 2, stroke_for_rgb(eff));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_template_tokens_and_build_gates_cleanly() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .map(|r| r.join("assets").join("shell_styles").join("profiles.json"));
        if let Some(p) = path
            && p.is_file()
        {
            let file = load_profiles_file(&p).expect("parse profiles.json");
            let tb = select_profile_for_build(&file.taskbar_profiles, 26300).expect("tb 26300");
            assert_eq!(tb.presets.len(), 14);
            let sm_26300 =
                select_profile_for_build(&file.start_menu_profiles, 26300).expect("sm 26300");
            assert_eq!(sm_26300.presets.len(), 8);
            assert!(!sm_26300.presets.iter().any(|x| x.id == "side_by_side"));

            let sm_22631 =
                select_profile_for_build(&file.start_menu_profiles, 22631).expect("sm 22631");
            assert!(sm_22631.presets.iter().any(|x| x.id == "side_by_side"));

            let params = StyleTemplateParams {
                accent_rgb: 0x38BDF8,
                custom_tint_rgb: Some(0x1D4ED8),
                opacity_pct: 75,
            };
            for preset in &tb.presets {
                let rules = resolve_preset_rules(tb, &preset.id, params).expect("resolve tb");
                assert!(preset.id == "initial_setting" || !rules.is_empty());
            }
            for preset in &sm_26300.presets {
                let rules =
                    resolve_preset_rules(sm_26300, &preset.id, params).expect("resolve sm");
                assert!(preset.id == "initial_setting" || !rules.is_empty());
            }
        }
    }
}
