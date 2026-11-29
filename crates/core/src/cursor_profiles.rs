//! Opt-in per-app cursor profile resolution and validation (`M2.3`, `ADR-0011`).

use std::collections::BTreeMap;
use std::path::Path;

use crate::config_reload::val_err;
use crate::cursors::CursorConfig;
use crate::error::CoreError;

/// Maximum configured per-application cursor profile entries.
pub const MAX_PER_APP_CURSOR_PROFILES: usize = 64;

/// Validates `per_app_profiles` executable keys and target cursor pack slugs.
pub fn validate_per_app_profiles(map: &BTreeMap<String, String>) -> Result<(), CoreError> {
    if map.len() > MAX_PER_APP_CURSOR_PROFILES {
        return Err(val_err(
            "cursors.per_app_profiles",
            "must not exceed 64 entries",
        ));
    }
    for (exe, pack_id) in map {
        let k = exe.trim();
        if k.is_empty()
            || k.len() > 128
            || k.contains('/')
            || k.contains('\\')
            || k.contains("..")
            || k.contains(':')
            || !k.chars().all(|c| c.is_ascii_graphic())
        {
            return Err(val_err(
                "cursors.per_app_profiles",
                "executable key must be a safe basename (e.g. code.exe)",
            ));
        }
        let v = pack_id.trim();
        if v.is_empty()
            || !v
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(val_err(
                "cursors.per_app_profiles",
                "pack id must be a valid alphanumeric/underscore/hyphen slug",
            ));
        }
    }
    Ok(())
}

/// Normalizes an executable path or filename into a lowercase basename key.
#[must_use]
pub fn normalize_process_key(raw: &str) -> String {
    let trimmed = raw.trim();
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

/// Resolves the desired cursor pack for `fg_exe`, falling back to `cfg.active_pack`.
#[must_use]
pub fn resolve_pack_for_process<'a>(cfg: &'a CursorConfig, fg_exe: Option<&str>) -> &'a str {
    if cfg.per_app_profiles.is_empty() {
        return &cfg.active_pack;
    }
    let Some(raw) = fg_exe else {
        return &cfg.active_pack;
    };
    let needle = normalize_process_key(raw);
    if needle.is_empty() {
        return &cfg.active_pack;
    }
    for (exe_key, pack_id) in &cfg.per_app_profiles {
        if exe_key.trim().eq_ignore_ascii_case(&needle) {
            return pack_id;
        }
    }
    &cfg.active_pack
}
