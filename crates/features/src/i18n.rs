//! Embedded `en` and `ar` localization catalogs (`locales/en.toml`, `locales/ar.toml`).

#![allow(missing_docs)]

use deskr_platform::TrayMenuLabels;
use deskr_ui_kit::LayoutDirection;
use serde::Deserialize;

const EN_TOML: &str = include_str!("../../../locales/en.toml");
const AR_TOML: &str = include_str!("../../../locales/ar.toml");

/// Context menu strings (`[box_menu]`).
#[derive(Debug, Clone, Deserialize)]
pub struct BoxMenuStrings {
    pub create_box: String,
    pub view: String,
    pub view_grid: String,
    pub view_list: String,
    pub icon_small: String,
    pub icon_medium: String,
    pub icon_large: String,
    pub show_names: String,
    pub sort_by: String,
    pub sort_none: String,
    pub sort_name: String,
    pub sort_size: String,
    pub sort_type: String,
    pub sort_date_created: String,
    pub sort_date_modified: String,
    pub sort_date_added: String,
    pub sort_usage: String,
    pub sort_reverse: String,
    pub rules: String,
    pub settings: String,
    pub refresh_icons: String,
    pub rename: String,
    pub freeze: String,
    pub unfreeze: String,
    pub remove: String,
    pub roll_up: String,
    pub roll_down: String,
    pub maximize: String,
    pub restore: String,
    pub show_all_boxes: String,
    pub hide_all_boxes: String,
}

/// Box surface UI strings (`[box_ui]`).
#[derive(Debug, Clone, Deserialize)]
pub struct BoxUiStrings {
    pub filter_placeholder: String,
    pub missing_item_badge: String,
    pub cleanup_missing: String,
    pub empty_tab: String,
    pub add_tab: String,
    pub new_box_title: String,
    pub untitled_tab: String,
}

/// System tray strings (`[tray]`).
#[derive(Debug, Clone, Deserialize)]
pub struct TrayStrings {
    pub open_center: String,
    pub show_boxes: String,
    pub hide_boxes: String,
    pub restore_defaults: String,
    pub exit_cleanly: String,
}

/// Control Center strings (`[center]`).
#[derive(Debug, Clone, Deserialize)]
pub struct CenterStrings {
    pub window_title: String,
    pub nav_boxes: String,
    pub nav_wallpapers: String,
    pub nav_themes: String,
    pub nav_cursors: String,
    pub nav_settings: String,
    pub safe_mode_banner: String,
    pub clear_safe_mode: String,
    pub restore_defaults: String,
    pub copy_diagnostics: String,
    pub copied_diagnostics: String,
    pub language: String,
    pub locale_en: String,
    pub locale_ar: String,
    pub theme: String,
    pub theme_system: String,
    pub theme_light: String,
    pub theme_dark: String,
    pub theme_hc: String,
    pub autostart: String,
    pub hide_desktop_icons: String,
    pub unboxed_icons: String,
    pub cursor_fade: String,
    pub frosted_glass: String,
    pub double_click_toggle: String,
    pub hotkeys_heading: String,
    pub hotkey_toggle_boxes: String,
    pub hotkey_open_center: String,
    pub hotkey_quick_filter: String,
    pub hotkey_quick_create: String,
    pub boxes_heading: String,
    pub select_box: String,
    pub rename_box: String,
    pub freeze_box: String,
    pub opacity: String,
    pub away_opacity: String,
    pub box_color: String,
    pub box_color_default: String,
    pub title_font: String,
    pub title_font_size: String,
    pub title_visibility: String,
    pub title_always: String,
    pub title_mouseover: String,
    pub title_never: String,
    pub title_tab: String,
    pub tabs_heading: String,
    pub add_tab: String,
    pub remove_tab: String,
    pub sort_mode: String,
    pub view_mode: String,
    pub snapshots_heading: String,
    pub create_snapshot: String,
    pub restore_snapshot: String,
    pub create_box_btn: String,
    pub wallpapers_heading: String,
    pub wp_mode_off: String,
    pub wp_mode_static: String,
    pub wp_mode_slideshow: String,
    pub wp_mode_day_night: String,
    pub wp_fit: String,
    pub wp_fit_fill: String,
    pub wp_fit_fit: String,
    pub wp_fit_stretch: String,
    pub wp_fit_tile: String,
    pub wp_fit_center: String,
    pub wp_fit_span: String,
    pub wp_schedule: String,
    pub wp_sched_interval: String,
    pub wp_sched_tod: String,
    pub wp_sched_login: String,
    pub wp_shuffle: String,
    pub wp_next_slide: String,
    pub wp_import_pictures: String,
    pub wp_pick_files: String,
    pub wp_drop_hint: String,
    pub wp_autopause_heading: String,
    pub wp_pause_fullscreen: String,
    pub wp_pause_covered: String,
    pub wp_pause_battery: String,
    pub wp_pause_locked: String,
    pub wp_pause_remote: String,
    pub wp_pause_idle: String,
    pub wp_candidates: String,
    pub wp_status_active: String,
    pub wp_status_paused: String,
    pub cursors_heading: String,
    pub cur_preview: String,
    pub cur_roles_unit: String,
    pub cur_enable: String,
    pub cur_pack_vector: String,
    pub cur_size_heading: String,
    pub cur_click_ripple: String,
    pub cur_spotlight: String,
    pub cur_import_pack: String,
    pub cur_export_pack: String,
    pub cur_restore_defaults: String,
    pub cur_roles_heading: String,
    pub cur_role_set: String,
    pub cur_role_clear: String,
    pub cur_role_using_pack: String,
    pub themes_heading: String,
    pub th_preview_label: String,
    pub th_import: String,
    pub th_revert: String,
    pub th_export: String,
    pub th_pers_heading: String,
    pub th_pers_enable: String,
    pub th_taskbar_left: String,
    pub th_taskbar_center: String,
    pub th_taskbar_autohide: String,
    pub th_taskbar_transparency: String,
    pub th_icon_size: String,
    pub th_icon_spacing: String,
    pub th_default_label: String,
}

/// First-run wizard strings (`[wizard]`).
#[derive(Debug, Clone, Deserialize)]
pub struct WizardStrings {
    pub title: String,
    pub step_1_title: String,
    pub step_1_subtitle: String,
    pub preset_auto: String,
    pub preset_auto_desc: String,
    pub preset_empty: String,
    pub preset_empty_desc: String,
    pub step_2_title: String,
    pub step_2_subtitle: String,
    pub locale_en: String,
    pub locale_ar: String,
    pub step_3_title: String,
    pub step_3_subtitle: String,
    pub summary_auto: String,
    pub summary_empty: String,
    pub back: String,
    pub next: String,
    pub finish: String,
}

/// Complete localized string table loaded from `locales/{en,ar}.toml`.
#[derive(Debug, Clone, Deserialize)]
pub struct LocaleCatalog {
    /// Active BCP-47 locale tag (`"en"` or `"ar"`).
    #[serde(skip)]
    pub locale: String,
    /// Box context menu strings.
    pub box_menu: BoxMenuStrings,
    /// Box surface UI strings.
    pub box_ui: BoxUiStrings,
    /// System tray menu strings.
    pub tray: TrayStrings,
    /// Control Center strings.
    pub center: CenterStrings,
    /// First-run wizard strings.
    pub wizard: WizardStrings,
}

impl LocaleCatalog {
    /// Loads the catalog for `"en"` or `"ar"`, falling back cleanly to English.
    #[must_use]
    pub fn for_locale(locale: &str) -> Self {
        let is_ar = locale.eq_ignore_ascii_case("ar") || locale.starts_with("ar-");
        let (tag, raw) = if is_ar {
            ("ar", AR_TOML)
        } else {
            ("en", EN_TOML)
        };
        let mut parsed: Self = toml::from_str(raw).unwrap_or_else(|_| {
            toml::from_str(EN_TOML).unwrap_or_else(|e| panic!("embedded en.toml invalid: {e}"))
        });
        parsed.locale = tag.to_owned();
        parsed
    }

    /// Returns [`LayoutDirection::Rtl`] for Arabic and [`LayoutDirection::Ltr`] otherwise.
    #[must_use]
    pub fn direction(&self) -> LayoutDirection {
        if self.locale == "ar" {
            LayoutDirection::Rtl
        } else {
            LayoutDirection::Ltr
        }
    }

    /// Builds localized system tray menu labels.
    #[must_use]
    pub fn to_tray_labels(&self) -> TrayMenuLabels {
        TrayMenuLabels {
            open_center: self.tray.open_center.clone(),
            show_boxes: self.tray.show_boxes.clone(),
            hide_boxes: self.tray.hide_boxes.clone(),
            restore_defaults: self.tray.restore_defaults.clone(),
            exit_cleanly: self.tray.exit_cleanly.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn collect_keys(prefix: &str, val: &toml::Value, out: &mut BTreeSet<String>) {
        if let Some(tbl) = val.as_table() {
            for (k, v) in tbl {
                let path = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                if v.is_table() {
                    collect_keys(&path, v, out);
                } else {
                    out.insert(path);
                }
            }
        }
    }

    fn collect_values(val: &toml::Value, out: &mut Vec<String>) {
        match val {
            toml::Value::String(s) => out.push(s.clone()),
            toml::Value::Table(tbl) => {
                for v in tbl.values() {
                    collect_values(v, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn en_and_ar_have_exact_key_parity_and_restraint() {
        let en_val: toml::Value = toml::from_str(EN_TOML).expect("en.toml");
        let ar_val: toml::Value = toml::from_str(AR_TOML).expect("ar.toml");
        let mut en_keys = BTreeSet::new();
        let mut ar_keys = BTreeSet::new();
        collect_keys("", &en_val, &mut en_keys);
        collect_keys("", &ar_val, &mut ar_keys);
        assert_eq!(en_keys, ar_keys);

        let mut strings = Vec::new();
        collect_values(&en_val, &mut strings);
        collect_values(&ar_val, &mut strings);
        for s in &strings {
            assert!(!s.trim().is_empty());
            assert!(!s.contains('!'));
            let lower = s.to_ascii_lowercase();
            for banned in [
                "itop",
                "stardock",
                "fences",
                "windhawk",
                "apple",
                "dynamic island",
            ] {
                assert!(!lower.contains(banned), "banned term '{banned}' in '{s}'");
            }
            assert!(!s.chars().any(|c| (0x1F300..=0x1FAFF).contains(&(c as u32))));
        }

        let en = LocaleCatalog::for_locale("en");
        let ar = LocaleCatalog::for_locale("ar");
        assert_eq!(en.direction(), LayoutDirection::Ltr);
        assert_eq!(ar.direction(), LayoutDirection::Rtl);
    }
}
