use super::*;

#[test]
fn crash_breaker_trips_only_on_two_restarts_within_30s_window() {
    let mut cb = XamlCrashCircuitBreaker::default();
    cb.mark_active_mutation(Duration::from_secs(10));
    assert!(
        cb.record_restart("explorer.exe", Duration::from_secs(15))
            .is_none()
    );
    let tripped = cb.record_restart("explorer.exe", Duration::from_secs(28));
    assert!(tripped.is_some());

    cb.reset();
    cb.mark_active_mutation(Duration::from_secs(100));
    assert!(
        cb.record_restart("explorer.exe", Duration::from_secs(140))
            .is_none()
    );
}

#[test]
fn parses_build_strings_and_loads_bundled_profiles() {
    assert_eq!(parse_windows_build_number("10.0.26300.9711"), 26300);
    assert_eq!(
        parse_windows_build_number("Windows Build 26300.9711"),
        26300
    );
    assert_eq!(parse_windows_build_number("22631"), 22631);
    assert_eq!(parse_windows_build_number("Windows (unknown build)"), 0);
    assert_eq!(parse_windows_build_number("linux-stub"), 0);
    let dir = crate::resolve_bundled_assets_dir();
    let profiles = load_shell_style_profiles(None, dir.as_deref()).expect("profiles.json");
    assert!(select_shell_profile_candidates(&profiles.taskbar_profiles, 19045).is_empty());
    let sm_24h2_candidates = select_shell_profile_candidates(&profiles.start_menu_profiles, 26100);
    assert_eq!(sm_24h2_candidates.len(), 2);
    assert_eq!(sm_24h2_candidates[0].id, "win11_start_legacy_22621_26199");
    assert_eq!(
        sm_24h2_candidates[1].id,
        "win11_start_blended_flex_26300_plus"
    );
    let tb = select_shell_profile(&profiles.taskbar_profiles, 26300).expect("tb");
    assert_eq!(tb.presets.len(), 14);
    let sm = select_shell_profile(&profiles.start_menu_profiles, 26300).expect("sm");
    assert_eq!(sm.presets.len(), 13);
    let sm_legacy = select_shell_profile(&profiles.start_menu_profiles, 22631).expect("sm legacy");
    assert_eq!(sm_legacy.presets.len(), 11);
    let morph = start_menu_folder_morph_rules();
    assert_eq!(morph.len(), 13);
    let lg = sm
        .presets
        .iter()
        .find(|p| p.id == "liquid_glass")
        .expect("lg");
    let mut expanded = expand_shell_preset_rules(
        lg,
        ShellTemplateParams {
            accent_rgb: 0x38BDF8,
            custom_tint_rgb: None,
            opacity_pct: 75,
        },
    );
    apply_start_menu_folder_morph_overrides(&mut expanded);
    assert_eq!(
        expanded
            .iter()
            .filter(
                |r| r.selector.name.as_deref() == Some("LightDismissLayer") && r.property == "Fill"
            )
            .count(),
        1
    );
    assert!(expanded.iter().any(|r| r.id == "sm_folder_morph_coord"));
}

fn assert_preset_opacity_scales(preset: &ShellPresetDef, target_prop: &str, target_name: &str) {
    let mut prev = (None::<u8>, None::<f64>, None::<f64>, None::<f64>);
    for op in [0u8, 25, 50, 82, 100] {
        let params = ShellTemplateParams {
            accent_rgb: 0x38BDF8,
            custom_tint_rgb: Some(0xBE123C),
            opacity_pct: op,
        };
        let rules = expand_shell_preset_rules(preset, params);
        let brush = &rules
            .iter()
            .find(|r| r.property == target_prop && r.selector.name.as_deref() == Some(target_name))
            .unwrap_or_else(|| panic!("preset {} missing {target_name} {target_prop}", preset.id))
            .value;
        match brush.get("kind").and_then(Value::as_str) {
            Some("acrylic_brush") => {
                let tint = brush["tint_opacity"].as_f64().unwrap();
                let lum = brush["tint_luminosity_opacity"].as_f64().unwrap();
                let bop = brush["opacity"].as_f64().unwrap();
                let fb = brush["fallback_color"].as_str().unwrap();
                let alpha = u8::from_str_radix(&fb[1..3], 16).unwrap();
                assert!(
                    prev.0.is_none_or(|p| alpha > p),
                    "{} fb {fb}@{op}",
                    preset.id
                );
                assert!(prev.1.is_none_or(|p| tint > p), "{} tint@{op}", preset.id);
                assert!(prev.2.is_none_or(|p| lum > p), "{} lum@{op}", preset.id);
                assert!(prev.3.is_none_or(|p| bop > p), "{} bop@{op}", preset.id);
                prev = (Some(alpha), Some(tint), Some(lum), Some(bop));
            }
            Some("solid_color_brush") => {
                let col = brush["color"].as_str().unwrap();
                let alpha = u8::from_str_radix(&col[1..3], 16).unwrap();
                assert!(
                    prev.0.is_none_or(|p| alpha > p),
                    "{} solid {col}@{op}",
                    preset.id
                );
                prev.0 = Some(alpha);
            }
            other => panic!("unexpected brush kind {other:?} on {}", preset.id),
        }
    }
}

#[test]
fn opacity_scales_monotonically_across_all_opacity_capable_taskbar_presets() {
    let dir = crate::resolve_bundled_assets_dir();
    let profiles = load_shell_style_profiles(None, dir.as_deref()).expect("profiles.json");
    let tb = select_shell_profile(&profiles.taskbar_profiles, 26300).expect("tb");
    for preset in tb.presets.iter().filter(|p| p.supports_custom_opacity) {
        assert_preset_opacity_scales(preset, "Fill", "BackgroundFill");
    }
}

#[test]
fn opacity_scales_monotonically_across_all_opacity_capable_start_menu_presets() {
    let dir = crate::resolve_bundled_assets_dir();
    let profiles = load_shell_style_profiles(None, dir.as_deref()).expect("profiles.json");
    let sm = select_shell_profile(&profiles.start_menu_profiles, 26300).expect("sm");
    let count = sm
        .presets
        .iter()
        .filter(|p| p.supports_custom_opacity)
        .count();
    assert_eq!(count, 12);
    for preset in sm.presets.iter().filter(|p| p.supports_custom_opacity) {
        assert_preset_opacity_scales(preset, "Background", "AcrylicBorder");
    }
}

fn assert_unified_bar_tray_transparent(tb: &ShellBuildProfile, unified_id: &str) {
    let preset = tb
        .presets
        .iter()
        .find(|p| p.id == unified_id)
        .expect(unified_id);
    let bg_margin = preset
        .rules
        .iter()
        .find(|r| r.selector.name.as_deref() == Some("BackgroundFill") && r.property == "Margin")
        .expect("unified outer margin");
    assert_eq!(bg_margin.value["value"].as_str(), Some("6,3,6,3"));
    for (prop, field, expected) in [
        ("Background", "color", "#00000000"),
        ("BorderBrush", "color", "#00000000"),
        ("BorderThickness", "value", "0,0,0,0"),
        ("CornerRadius", "value", "0,0,0,0"),
        ("Padding", "value", "0,0,0,0"),
    ] {
        let rule = preset
            .rules
            .iter()
            .find(|r| {
                r.selector.name.as_deref() == Some("SystemTrayFrameGrid") && r.property == prop
            })
            .unwrap_or_else(|| panic!("{unified_id} missing transparent tray {prop}"));
        assert_eq!(rule.value[field].as_str(), Some(expected));
    }
}

#[test]
fn taskbar_presets_avoid_hardcoded_widths_and_tray_seams() {
    let dir = crate::resolve_bundled_assets_dir();
    let profiles = load_shell_style_profiles(None, dir.as_deref()).expect("profiles.json");
    let tb = select_shell_profile(&profiles.taskbar_profiles, 26300).expect("tb");
    for preset in &tb.presets {
        for rule in &preset.rules {
            assert!(
                !matches!(rule.property.as_str(), "Width" | "MaxWidth"),
                "taskbar preset {} must not hardcode {} on {:?}",
                preset.id,
                rule.property,
                rule.selector
            );
        }
    }
    for unified_id in ["squircle", "matter"] {
        assert_unified_bar_tray_transparent(tb, unified_id);
    }
    for split_id in ["bubbles", "dock_like"] {
        let preset = tb
            .presets
            .iter()
            .find(|p| p.id == split_id)
            .expect(split_id);
        let pill = preset
            .rules
            .iter()
            .find(|r| {
                r.selector.name.as_deref() == Some("BackgroundFill") && r.property == "Margin"
            })
            .expect("dynamic pill margin");
        assert_eq!(
            pill.value["kind"].as_str(),
            Some("center_icons_pill_margin")
        );
        assert!(preset.rules.iter().any(|r| {
            r.selector.name.as_deref() == Some("BackgroundStroke") && r.property == "Visibility"
        }));
    }
}
