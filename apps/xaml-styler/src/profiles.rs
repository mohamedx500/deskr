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
    let t = f64::from(p.opacity_pct.min(100)) / 100.0;
    match v {
        serde_json::Value::String(s) => {
            if s == "{{OPACITY_FLOAT}}" {
                return serde_json::json!((t * 0.92).clamp(0.0, 0.95));
            }
            if s == "{{OPACITY_FLOAT_SOFT}}" {
                return serde_json::json!((t * 0.42).clamp(0.0, 0.56));
            }
            if s == "{{OPACITY_LIQUID}}" {
                return serde_json::json!((t * 0.24).clamp(0.0, 0.34));
            }
            if s == "{{OPACITY_LUMINOSITY}}" {
                return serde_json::json!((t * 0.85).clamp(0.0, 0.92));
            }
            if s == "{{OPACITY_LUMINOSITY_SOFT}}" {
                return serde_json::json!((t * 0.34).clamp(0.0, 0.48));
            }
            if s == "{{OPACITY_LIQUID_LUMINOSITY}}" {
                return serde_json::json!((t * 0.22).clamp(0.0, 0.32));
            }
            if s == "{{OPACITY_BRUSH}}" {
                return serde_json::json!(t.sqrt().clamp(0.0, 1.0));
            }
            if s == "{{OPACITY_BRUSH_BLUR}}" {
                return serde_json::json!(if t <= 0.0 {
                    0.0
                } else {
                    (0.88 + 0.12 * t.sqrt()).clamp(0.0, 1.0)
                });
            }
            if s == "{{OPACITY_BRUSH_SOFT}}" {
                return serde_json::json!((t.sqrt() * 0.92).clamp(0.0, 0.92));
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

fn replace_hex_token(out: &mut String, prefix: &str, f: impl Fn(&str) -> String) {
    while let Some(start) = out.find(prefix) {
        let rest = &out[start + prefix.len()..];
        let Some(end) = rest.find("}}") else {
            break;
        };
        let repl = f(&rest[..end]);
        out.replace_range(start..start + prefix.len() + end + 2, &repl);
    }
}

fn expand_str_tokens(s: &str, p: StyleTemplateParams) -> String {
    let eff_accent = p.custom_tint_rgb.unwrap_or(p.accent_rgb) & 0x00FF_FFFF;
    let accent_hex = format!("{:06X}", p.accent_rgb & 0x00FF_FFFF);
    let tint_hex = format!("{eff_accent:06X}");
    let pct = u32::from(p.opacity_pct.min(100));
    let op_byte = ((pct * 255 + 50) / 100).min(255) as u8;
    let op_soft_byte = ((pct * 215 + 50) / 100).min(215) as u8;
    let op_liquid_byte = ((pct * 182 + 50) / 100).min(182) as u8;

    let mut out = s
        .replace("{{ACCENT_RGB}}", &accent_hex)
        .replace("{{TINT_RGB}}", &tint_hex)
        .replace("{{OPACITY_HEX}}", &format!("{op_byte:02X}"))
        .replace("{{OPACITY_HEX_SOFT}}", &format!("{op_soft_byte:02X}"))
        .replace("{{OPACITY_HEX_LIQUID}}", &format!("{op_liquid_byte:02X}"))
        .replace("{{THEME_ACCENT}}", theme_for_rgb(eff_accent))
        .replace("{{STROKE_ACCENT}}", stroke_for_rgb(eff_accent));

    replace_hex_token(&mut out, "{{TINT_OR_", |fb| {
        p.custom_tint_rgb
            .map(|rgb| format!("{:06X}", rgb & 0x00FF_FFFF))
            .unwrap_or_else(|| fb.to_owned())
    });
    replace_hex_token(&mut out, "{{THEME_OR_", |fb| {
        let fallback_rgb = u32::from_str_radix(fb, 16).unwrap_or(0x181C26);
        let eff = p.custom_tint_rgb.unwrap_or(fallback_rgb) & 0x00FF_FFFF;
        theme_for_rgb(eff).to_owned()
    });
    replace_hex_token(&mut out, "{{STROKE_OR_", |fb| {
        let fallback_rgb = u32::from_str_radix(fb, 16).unwrap_or(0x181C26);
        let eff = p.custom_tint_rgb.unwrap_or(fallback_rgb) & 0x00FF_FFFF;
        stroke_for_rgb(eff).to_owned()
    });
    for (prefix, slot) in [
        ("{{PLATE_ACT_BG_OR_", 0u8),
        ("{{PLATE_ACT_BRD_OR_", 1u8),
        ("{{PLATE_RUN_BG_OR_", 2u8),
        ("{{PLATE_RUN_BRD_OR_", 3u8),
    ] {
        replace_hex_token(&mut out, prefix, |fb| {
            let fallback_rgb = u32::from_str_radix(fb, 16).unwrap_or(0x181C26);
            let eff = p.custom_tint_rgb.unwrap_or(fallback_rgb) & 0x00FF_FFFF;
            plate_color_for_rgb(eff, slot).to_owned()
        });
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
            assert_eq!(sm_26300.presets.len(), 13);
            assert!(sm_26300.presets.iter().any(|x| x.id == "liquid_glass"));
            assert!(sm_26300.presets.iter().any(|x| x.id == "side_by_side"));
            assert!(sm_26300.presets.iter().any(|x| x.id == "university_menu"));

            let sm_22631 =
                select_profile_for_build(&file.start_menu_profiles, 22631).expect("sm 22631");
            assert_eq!(sm_22631.presets.len(), 11);
            assert!(sm_22631.presets.iter().any(|x| x.id == "side_by_side"));
            assert!(sm_22631.presets.iter().any(|x| x.id == "liquid_glass"));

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
            let lg_rules = resolve_preset_rules(sm_26300, "liquid_glass", params).expect("lg");
            assert!(lg_rules
                .iter()
                .any(|r| matches!(r.value, crate::protocol::PropertyValueSpec::LinearGradientBrush { .. })));
            let sbs_rules = resolve_preset_rules(sm_26300, "side_by_side", params).expect("sbs");
            assert!(sbs_rules
                .iter()
                .any(|r| matches!(r.value, crate::protocol::PropertyValueSpec::StartSideBySideOffset { .. })));

            // Verify acrylic & solid opacity expansion parity across 0..=100.
            let mut prev_bubbles_fb = None;
            let mut prev_bubbles_lum = None;
            let mut prev_bubbles_op = None;
            for op in [0u8, 25, 50, 100] {
                let rules = resolve_preset_rules(
                    tb,
                    "bubbles",
                    StyleTemplateParams {
                        accent_rgb: 0x38BDF8,
                        custom_tint_rgb: Some(0xBE123C),
                        opacity_pct: op,
                    },
                )
                .expect("resolve bubbles");
                let crate::protocol::PropertyValueSpec::AcrylicBrush {
                    tint_luminosity_opacity,
                    fallback_color,
                    opacity,
                    ..
                } = &rules[0].value
                else {
                    panic!("expected AcrylicBrush on bubbles[0]");
                };
                let fb_alpha = u8::from_str_radix(&fallback_color[1..3], 16).unwrap();
                let lum = tint_luminosity_opacity.expect("lum");
                let br_op = opacity.expect("opacity");
                assert!(prev_bubbles_fb.is_none_or(|p| fb_alpha > p));
                assert!(prev_bubbles_lum.is_none_or(|p| lum > p));
                assert!(prev_bubbles_op.is_none_or(|p| br_op > p));
                prev_bubbles_fb = Some(fb_alpha);
                prev_bubbles_lum = Some(lum);
                prev_bubbles_op = Some(br_op);
            }
        }
    }
}
