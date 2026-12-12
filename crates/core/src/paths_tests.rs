use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

static PATH_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let seq = PATH_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "deskr_paths_{label}_{}_{seq}_{nanos}",
        std::process::id()
    ))
}

#[test]
fn portable_flag_redirects_all_storage_paths_to_exe_data_dir() {
    let base = temp_dir("portable");
    let exe_dir = base.join("bin");
    let local_app_data = base.join("local_app_data");
    assert!(fs::create_dir_all(&exe_dir).is_ok());
    assert!(fs::write(exe_dir.join(PORTABLE_FLAG_FILE), b"").is_ok());

    let paths = StoragePaths::resolve(Some(&exe_dir), Some(&local_app_data));
    assert!(paths.is_portable);
    let data = exe_dir.join("data");
    assert_eq!(paths.root_dir, data);
    assert_eq!(paths.config_toml, data.join("config.toml"));
    assert_eq!(paths.motion_toml, data.join("motion.toml"));
    assert_eq!(paths.store_db, data.join("deskr.redb"));
    assert_eq!(paths.journal_json, data.join("journal.json"));
    assert_eq!(paths.crash_history_json, data.join("crash_history.json"));
    assert_eq!(paths.icon_cache_dir, data.join("icon_cache"));
    assert_eq!(paths.preblur_cache_dir, data.join("preblur_cache"));
    assert_eq!(paths.assets_dir, data.join("assets"));
    assert_eq!(
        paths.user_wallpapers_dir,
        data.join("assets").join("wallpapers")
    );
    assert_eq!(paths.user_cursors_dir, data.join("assets").join("cursors"));
    assert_eq!(paths.user_themes_dir, data.join("assets").join("themes"));
    assert_eq!(
        paths.asset_trust_state_json,
        data.join("assets").join("trust_state.json")
    );
    assert_eq!(paths.logs_dir, data.join("logs"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn installed_mode_routes_all_storage_paths_under_local_app_data() {
    let base = temp_dir("installed");
    let exe_dir = base.join("bin");
    let local_app_data = base.join("local_app_data");
    assert!(fs::create_dir_all(&exe_dir).is_ok());

    let paths = StoragePaths::resolve(Some(&exe_dir), Some(&local_app_data));
    assert!(!paths.is_portable);
    let app_root = local_app_data.join("deskr");
    assert_eq!(paths.root_dir, app_root);
    assert_eq!(paths.store_db, app_root.join("deskr.redb"));
    assert_eq!(paths.journal_json, app_root.join("journal.json"));
    assert_eq!(
        paths.crash_history_json,
        app_root.join("crash_history.json")
    );
    assert_eq!(paths.config_toml, app_root.join("config.toml"));
    assert_eq!(paths.motion_toml, app_root.join("motion.toml"));
    assert_eq!(paths.icon_cache_dir, app_root.join("icon_cache"));
    assert_eq!(paths.preblur_cache_dir, app_root.join("preblur_cache"));
    assert_eq!(paths.assets_dir, app_root.join("assets"));
    assert_eq!(
        paths.user_wallpapers_dir,
        app_root.join("assets").join("wallpapers")
    );
    assert_eq!(
        paths.user_cursors_dir,
        app_root.join("assets").join("cursors")
    );
    assert_eq!(
        paths.user_themes_dir,
        app_root.join("assets").join("themes")
    );
    assert_eq!(paths.logs_dir, app_root.join("logs"));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn finds_verified_assets_in_nested_build_tree_ancestors_only() {
    let base = temp_dir("ancestor_assets");
    let nested = base.join("apps/center-ui/src-tauri/target/release");
    let decoy = base.join("apps/assets");
    let valid_wallpapers = base.join("assets/wallpapers");
    assert!(fs::create_dir_all(&nested).is_ok());
    assert!(fs::create_dir_all(&decoy).is_ok());
    assert!(fs::create_dir_all(&valid_wallpapers).is_ok());
    assert!(fs::write(valid_wallpapers.join("manifest.json"), b"{}").is_ok());

    assert_eq!(
        find_verified_assets_in_ancestors(&nested),
        Some(base.join("assets"))
    );

    let _ = fs::remove_dir_all(&base);
}
