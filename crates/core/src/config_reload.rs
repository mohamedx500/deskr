//! Hot-reload change-mask diffing, FNV-1a hashing, and bounded `config.toml` fuzzing.

use crate::config::{
    AppearanceConfig, BoxesConfig, Config, GeneralConfig, HotkeysConfig, LayoutConfig,
    LoggingConfig, MAX_CONFIG_BYTES, MIN_PERSISTENCE_DEBOUNCE_SECS, PerformanceConfig,
};
use crate::error::CoreError;
use crate::tabs::IconSize;

/// Bitmask of subsystems affected by a hot-reloaded [`Config`] change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ConfigChangeMask {
    /// Locale or RTL direction changed.
    pub locale_or_rtl: bool,
    /// Theme, opacity, or title appearance changed.
    pub appearance: bool,
    /// Grid/snap/view defaults changed.
    pub layout_snap: bool,
    /// Box behavior settings changed.
    pub boxes: bool,
    /// Global/local hotkeys changed.
    pub hotkeys: bool,
    /// Icon or GPU cache budgets changed.
    pub icon_budget: bool,
    /// Persistence debounce interval changed.
    pub persistence_debounce: bool,
    /// Log level or rotation limits changed.
    pub logging: bool,
    /// Local wallpaper mode, schedule, or images changed.
    pub wallpaper: bool,
    /// Custom cursor pack, size, overrides, or overlays changed.
    pub cursors: bool,
    /// Active theme or user-mode personalization changed.
    pub themes: bool,
    /// Widget host or widget instances changed.
    pub widgets: bool,
}

impl ConfigChangeMask {
    /// Computes which subsystems differ between `old` and `new`.
    #[must_use]
    pub fn diff(old: &Config, new: &Config) -> Self {
        Self {
            locale_or_rtl: old.general.locale != new.general.locale,
            appearance: old.appearance != new.appearance,
            layout_snap: old.layout != new.layout,
            boxes: old.boxes != new.boxes || old.general != new.general,
            hotkeys: old.hotkeys != new.hotkeys,
            icon_budget: old.performance.icon_cache_max_bytes
                != new.performance.icon_cache_max_bytes
                || old.performance.icon_cache_max_entries != new.performance.icon_cache_max_entries
                || old.performance.gpu_bitmap_budget != new.performance.gpu_bitmap_budget,
            persistence_debounce: old.performance.persistence_debounce_secs
                != new.performance.persistence_debounce_secs,
            logging: old.logging != new.logging,
            wallpaper: old.wallpaper != new.wallpaper,
            cursors: old.cursors != new.cursors,
            themes: old.themes != new.themes,
            widgets: old.widgets != new.widgets,
        }
    }
}

/// Hot-reload state keeping the last valid [`Config`] on parse/validation errors.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigHotReload {
    /// Active validated configuration.
    pub current: Config,
    /// 64-bit FNV-1a hash of the last applied bytes.
    pub last_hash: u64,
    /// Most recent reload error message, cleared on successful reload.
    pub last_error: Option<String>,
}

impl ConfigHotReload {
    /// Initializes hot-reload tracking from an active configuration.
    #[must_use]
    pub fn new(current: Config, raw_bytes: &[u8]) -> Self {
        Self {
            current,
            last_hash: fnv1a_64(raw_bytes),
            last_error: None,
        }
    }

    /// Attempts to parse and apply `bytes`, keeping `current` untouched if validation fails.
    pub fn try_reload_bytes(&mut self, bytes: &[u8]) -> Result<ConfigChangeMask, CoreError> {
        let hash = fnv1a_64(bytes);
        if hash == self.last_hash {
            self.last_error = None;
            return Ok(ConfigChangeMask::default());
        }
        let text = match std::str::from_utf8(bytes) {
            Ok(s) => s,
            Err(err) => {
                let msg = format!("config.toml is not valid UTF-8: {err}");
                self.last_error = Some(msg.clone());
                return Err(CoreError::Serialization(msg));
            }
        };
        match Config::parse_and_validate(text) {
            Ok(next) => {
                let mask = ConfigChangeMask::diff(&self.current, &next);
                self.current = next;
                self.last_hash = hash;
                self.last_error = None;
                Ok(mask)
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                Err(err)
            }
        }
    }
}

/// Deterministic 64-bit FNV-1a hash used to ignore no-op config watcher notifications.
#[must_use]
pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Bounded (`<= 256 KiB`), panic-free fuzz entrypoint for `config.toml` parsing.
pub fn fuzz_parse_config(raw: &[u8]) {
    if raw.len() > MAX_CONFIG_BYTES {
        return;
    }
    if let Ok(text) = std::str::from_utf8(raw)
        && let Ok(cfg) = Config::parse_and_validate(text)
    {
        let _ = cfg.to_toml_string();
    }
}

pub(crate) fn validate_general_and_appearance(
    general: &GeneralConfig,
    app: &AppearanceConfig,
) -> Result<(), CoreError> {
    if general.locale != "en" && general.locale != "ar" {
        return Err(val_err("general.locale", "must be 'en' or 'ar'"));
    }
    if general.safe_mode_crash_threshold == 0 || general.safe_mode_window_secs == 0 {
        return Err(val_err("general.safe_mode", "thresholds must be positive"));
    }
    if !(0.05..=1.0).contains(&app.default_box_opacity)
        || !(0.05..=1.0).contains(&app.default_away_opacity)
    {
        return Err(val_err("appearance.opacity", "must be within 0.05..=1.0"));
    }
    crate::appearance::validate_color_rgb(
        "appearance.default_box_color_rgb",
        app.default_box_color_rgb,
    )?;
    if app.title_font_family.trim().is_empty()
        || !app.title_font_size_dip.is_finite()
        || !(8.0..=32.0).contains(&app.title_font_size_dip)
    {
        return Err(val_err("appearance.title_font", "invalid font family/size"));
    }
    Ok(())
}

pub(crate) fn validate_layout_and_boxes(
    lay: &LayoutConfig,
    boxes: &BoxesConfig,
    hotkeys: &HotkeysConfig,
) -> Result<(), CoreError> {
    if !(4.0..=64.0).contains(&lay.grid_step_dip)
        || !(0.0..=64.0).contains(&lay.snap_threshold_dip)
        || !(0.0..=48.0).contains(&lay.box_gap_dip)
    {
        return Err(val_err("layout", "snap/grid metrics out of bounds"));
    }
    IconSize::Custom(lay.default_icon_size_dip).validate()?;
    if boxes.inbox_box_name.trim().is_empty() || !(1..=100).contains(&boxes.max_auto_snapshots) {
        return Err(val_err("boxes", "invalid inbox name or snapshot cap"));
    }
    if hotkeys.toggle_boxes.trim().is_empty()
        || hotkeys.open_control_center.trim().is_empty()
        || hotkeys.quick_filter_focus.trim().is_empty()
        || hotkeys.quick_create_box.trim().is_empty()
    {
        return Err(val_err("hotkeys", "hotkey bindings must not be empty"));
    }
    crate::hotkeys::validate_hotkey_chord(&hotkeys.toggle_boxes)?;
    crate::hotkeys::validate_hotkey_chord(&hotkeys.open_control_center)?;
    crate::hotkeys::validate_hotkey_chord(&hotkeys.quick_filter_focus)?;
    crate::hotkeys::validate_hotkey_chord(&hotkeys.quick_create_box)?;
    Ok(())
}

pub(crate) fn validate_perf_and_logging(
    perf: &PerformanceConfig,
    log: &LoggingConfig,
) -> Result<(), CoreError> {
    if perf.persistence_debounce_secs < MIN_PERSISTENCE_DEBOUNCE_SECS {
        return Err(val_err(
            "performance.persistence_debounce_secs",
            "must be >= 10 seconds",
        ));
    }
    if !(64 * 1024..=64 * 1024 * 1024).contains(&perf.icon_cache_max_bytes)
        || !(32..=4096).contains(&perf.icon_cache_max_entries)
        || !(32..=perf.icon_cache_max_entries).contains(&perf.gpu_bitmap_budget)
    {
        return Err(val_err("performance.icon_cache", "cache bounds invalid"));
    }
    if !(1..=32).contains(&log.max_log_files)
        || !(64 * 1024..=32 * 1024 * 1024).contains(&log.max_log_bytes)
    {
        return Err(val_err("logging", "log rotation bounds invalid"));
    }
    Ok(())
}

pub(crate) fn val_err(field: &'static str, msg: &str) -> CoreError {
    CoreError::Validation {
        field,
        reason: msg.to_owned(),
    }
}
