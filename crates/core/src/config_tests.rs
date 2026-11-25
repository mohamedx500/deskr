use super::*;

#[test]
fn default_config_round_trips_toml_and_validates() {
    let cfg = Config::default();
    let encoded = cfg.to_toml_string().expect("serialize default config");
    let decoded = Config::parse_and_validate(&encoded).expect("parse default config");
    assert_eq!(decoded, cfg);
}

#[test]
fn config_rejects_debounce_below_10s_and_bad_gpu_budget() {
    let bad_debounce = "[performance]\npersistence_debounce_secs = 5\n";
    assert!(matches!(
        Config::parse_and_validate(bad_debounce),
        Err(CoreError::Validation {
            field: "performance.persistence_debounce_secs",
            ..
        })
    ));

    let bad_budget = "[performance]\nicon_cache_max_entries = 128\ngpu_bitmap_budget = 256\n";
    assert!(matches!(
        Config::parse_and_validate(bad_budget),
        Err(CoreError::Validation {
            field: "performance.icon_cache",
            ..
        })
    ));
}

#[test]
fn hot_reload_retains_last_valid_config_on_error_and_computes_diff() {
    let initial = Config::default();
    let initial_bytes = initial.to_toml_string().expect("serialize").into_bytes();
    let mut reload = ConfigHotReload::new(initial, &initial_bytes);

    // No-op reload with same bytes yields empty mask.
    let noop_mask = reload
        .try_reload_bytes(&initial_bytes)
        .expect("noop reload");
    assert_eq!(noop_mask, ConfigChangeMask::default());

    // Invalid edit preserves previous config and records error.
    let broken = b"[general]\nlocale = \"fr\"\n";
    assert!(reload.try_reload_bytes(broken).is_err());
    assert_eq!(reload.current.general.locale, "en");
    assert!(reload.last_error.is_some());

    // Valid Arabic edit applies cleanly and flags locale_or_rtl.
    let valid_ar = b"\xEF\xBB\xBF[general]\nlocale = \"ar\"\n";
    let mask = reload.try_reload_bytes(valid_ar).expect("valid ar reload");
    assert!(mask.locale_or_rtl);
    assert!(!mask.appearance);
    assert_eq!(reload.current.general.locale, "ar");
    assert!(reload.last_error.is_none());

    // Error followed by reverting to the exact last-valid bytes clears last_error.
    assert!(reload.try_reload_bytes(broken).is_err());
    assert!(reload.last_error.is_some());
    let reverted_mask = reload.try_reload_bytes(valid_ar).expect("revert to valid");
    assert_eq!(reverted_mask, ConfigChangeMask::default());
    assert!(reload.last_error.is_none());
}
