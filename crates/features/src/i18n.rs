//! Embedded `en` and `ar` localization catalogs (`locales/en.toml`, `locales/ar.toml`).

#![allow(missing_docs)]

use deskr_platform::TrayMenuLabels;
use deskr_ui_kit::{LayoutDirection, WidgetLabels};
use serde::{Deserialize, Serialize};

const EN_TOML: &str = include_str!("../../../locales/en.toml");
const AR_TOML: &str = include_str!("../../../locales/ar.toml");

/// Context menu strings (`[box_menu]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    pub return_to_desktop: String,
    pub roll_up: String,
    pub roll_down: String,
    pub auto_rollup: String,
    pub maximize: String,
    pub restore: String,
    pub show_all_boxes: String,
    pub hide_all_boxes: String,
}

/// Box surface UI strings (`[box_ui]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoxUiStrings {
    pub filter_placeholder: String,
    pub missing_item_badge: String,
    pub cleanup_missing: String,
    pub empty_tab: String,
    pub add_tab: String,
    pub new_tab_prefix: String,
    pub new_box_title: String,
    pub untitled_tab: String,
}

/// System tray strings (`[tray]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrayStrings {
    pub open_center: String,
    pub show_boxes: String,
    pub hide_boxes: String,
    pub restore_defaults: String,
    pub exit_cleanly: String,
}

/// Control Center strings (`[center]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CenterStrings {
    pub window_title: String,
    pub nav_boxes: String,
    pub nav_wallpapers: String,
    pub nav_themes: String,
    pub nav_widgets: String,
    pub nav_cursors: String,
    pub nav_settings: String,
    pub search_placeholder: String,
    pub search_clear: String,
    pub search_no_matches: String,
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
    pub active_badge: String,
    pub previewing_badge: String,
    pub cur_gallery_heading: String,
    pub cur_apply_theme: String,
    pub wp_gallery_heading: String,
    pub wp_apply_static: String,
    pub wp_apply_day_night: String,
    pub th_gallery_heading: String,
    pub th_apply_selected: String,
    pub box_empty_note: String,
    pub opt_in_updates: String,
    pub check_updates_btn: String,
    pub updates_opt_in_disabled: String,
    pub updates_up_to_date: String,
    pub updates_available_prefix: String,
    pub updates_checking: String,
    pub updates_managed_by_store: String,
    pub updates_open_store: String,
    pub updates_download_install: String,
    pub updates_view_github: String,
    pub updates_cancel: String,
    pub updates_retry: String,
    pub updates_fetching_checksums: String,
    pub updates_downloading: String,
    pub updates_verifying: String,
    pub updates_staging: String,
    pub updates_applying: String,
}

/// First-run wizard strings (`[wizard]`).
#[derive(Debug, Clone, Serialize, Deserialize)]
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

/// Core desktop widget strings (`[widgets]`, `M3`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WidgetStrings {
    pub heading: String,
    pub enable_host: String,
    pub seed_four: String,
    pub add_clock: String,
    pub add_calendar: String,
    pub add_notes: String,
    pub add_pomodoro: String,
    pub preview_label: String,
    pub clock_title: String,
    pub calendar_title: String,
    pub notes_title: String,
    pub pomodoro_title: String,
    pub pinned_label: String,
    pub unpinned_label: String,
    pub remove_widget: String,
    pub skin_digital: String,
    pub skin_analog_min: String,
    pub skin_analog_classic: String,
    pub clock_24h: String,
    pub clock_seconds: String,
    pub clock_arabic_digits: String,
    pub import_ics: String,
    pub empty_agenda: String,
    pub notes_preset_cycle: String,
    pub notes_clear: String,
    pub pomo_focus: String,
    pub pomo_break: String,
    pub pomo_start: String,
    pub pomo_pause: String,
    pub pomo_reset: String,
    pub pomo_skip: String,
    pub pomo_duration_cycle: String,
    pub catalog_heading: String,
    pub active_heading: String,
    pub clock_desc: String,
    pub calendar_desc: String,
    pub notes_desc: String,
    pub pomodoro_desc: String,
}

/// Complete localized string table loaded from `locales/{en,ar}.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocaleCatalog {
    /// Active BCP-47 locale tag (`"en"` or `"ar"`).
    #[serde(default)]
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
    /// Core desktop widget strings (`M3`).
    pub widgets: WidgetStrings,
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
    /// Builds borrowed [`WidgetLabels`] for `deskr-ui-kit` widget rendering.
    #[must_use]
    pub fn widget_labels(&self) -> WidgetLabels<'_> {
        WidgetLabels {
            clock_title: &self.widgets.clock_title,
            calendar_title: &self.widgets.calendar_title,
            notes_title: &self.widgets.notes_title,
            pomodoro_title: &self.widgets.pomodoro_title,
            pinned_label: &self.widgets.pinned_label,
            unpinned_label: &self.widgets.unpinned_label,
            import_ics: &self.widgets.import_ics,
            empty_agenda: &self.widgets.empty_agenda,
            pomo_focus: &self.widgets.pomo_focus,
            pomo_break: &self.widgets.pomo_break,
            pomo_start: &self.widgets.pomo_start,
            pomo_pause: &self.widgets.pomo_pause,
            pomo_reset: &self.widgets.pomo_reset,
            pomo_skip: &self.widgets.pomo_skip,
        }
    }
}

#[cfg(test)]
#[path = "i18n_tests.rs"]
mod tests;
