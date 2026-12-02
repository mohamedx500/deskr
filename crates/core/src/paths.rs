//! Storage path resolution honoring `portable.flag` beside `deskr.exe`.

use std::path::{Path, PathBuf};

use crate::brand::PRODUCT_NAME;

/// Marker file placed beside `deskr.exe` to enable self-contained portable mode.
pub const PORTABLE_FLAG_FILE: &str = "portable.flag";

/// Canonical directory and file paths for `deskr` state, configuration, cache, and logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoragePaths {
    /// Base data root (`<exe_dir>/data` in portable mode, or `%LOCALAPPDATA%/deskr`).
    pub root_dir: PathBuf,
    /// Human-editable configuration file (`config.toml`).
    pub config_toml: PathBuf,
    /// Animation timing and spring profile file (`motion.toml`).
    pub motion_toml: PathBuf,
    /// Embedded `redb` store file (`deskr.redb`).
    pub store_db: PathBuf,
    /// Atomic OS-restoration journal (`journal.json`).
    pub journal_json: PathBuf,
    /// Persistent crash-history ring buffer (`crash_history.json`) for Safe Mode gating.
    pub crash_history_json: PathBuf,
    /// Bounded on-disk icon cache directory (`icon_cache`).
    pub icon_cache_dir: PathBuf,
    /// Bounded on-disk wallpaper pre-blur cache directory (`preblur_cache`).
    pub preblur_cache_dir: PathBuf,
    /// Installed and rasterized cursor packs directory (`cursors`, legacy compatible).
    pub cursors_dir: PathBuf,
    /// Installed and exported `.deskrtheme` bundles directory (`themes`, legacy compatible).
    pub themes_dir: PathBuf,
    /// Writable user and downloaded assets root (`assets` under `root_dir`).
    pub assets_dir: PathBuf,
    /// Writable user wallpapers directory (`assets/wallpapers`).
    pub user_wallpapers_dir: PathBuf,
    /// Writable user live wallpapers directory (`assets/live_wallpapers`).
    pub user_live_wallpapers_dir: PathBuf,
    /// Writable user cursor packs directory (`assets/cursors`).
    pub user_cursors_dir: PathBuf,
    /// Writable user `.deskrtheme` bundles directory (`assets/themes`).
    pub user_themes_dir: PathBuf,
    /// Staging directory for verified in-flight online catalog downloads (`assets/.staging`).
    pub user_catalog_staging_dir: PathBuf,
    /// Persisted anti-downgrade catalog trust state (`assets/trust_state.json`).
    pub asset_trust_state_json: PathBuf,
    /// Rotating log and diagnostic dump directory (`logs`).
    pub logs_dir: PathBuf,
    /// Whether `portable.flag` activated portable mode.
    pub is_portable: bool,
}

impl StoragePaths {
    /// Resolves all storage paths from optional executable directory and `%LOCALAPPDATA%`.
    #[must_use]
    pub fn resolve(exe_dir: Option<&Path>, local_app_data: Option<&Path>) -> Self {
        let (root_dir, is_portable) = resolve_root_dir(exe_dir, local_app_data);
        Self::from_root(root_dir, is_portable)
    }

    /// Builds canonical child paths under an explicit `root_dir`.
    #[must_use]
    pub fn from_root(root_dir: PathBuf, is_portable: bool) -> Self {
        let assets_dir = root_dir.join("assets");
        Self {
            config_toml: root_dir.join("config.toml"),
            motion_toml: root_dir.join("motion.toml"),
            store_db: root_dir.join(format!("{PRODUCT_NAME}.redb")),
            journal_json: root_dir.join("journal.json"),
            crash_history_json: root_dir.join("crash_history.json"),
            icon_cache_dir: root_dir.join("icon_cache"),
            preblur_cache_dir: root_dir.join("preblur_cache"),
            cursors_dir: root_dir.join("cursors"),
            themes_dir: root_dir.join("themes"),
            user_wallpapers_dir: assets_dir.join("wallpapers"),
            user_live_wallpapers_dir: assets_dir.join("live_wallpapers"),
            user_cursors_dir: assets_dir.join("cursors"),
            user_themes_dir: assets_dir.join("themes"),
            user_catalog_staging_dir: assets_dir.join(".staging"),
            asset_trust_state_json: assets_dir.join("trust_state.json"),
            assets_dir,
            logs_dir: root_dir.join("logs"),
            root_dir,
            is_portable,
        }
    }
}

fn resolve_root_dir(exe_dir: Option<&Path>, local_app_data: Option<&Path>) -> (PathBuf, bool) {
    if let Some(dir) = exe_dir
        && dir.join(PORTABLE_FLAG_FILE).is_file()
    {
        return (dir.join("data"), true);
    }
    if let Some(app_data) = local_app_data {
        return (app_data.join(PRODUCT_NAME), false);
    }
    (PathBuf::from("."), false)
}

/// Locates the shared read-only `assets/` directory (kept separate from `deskr.exe`).
#[must_use]
pub fn resolve_bundled_assets_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os("DESKR_ASSETS_DIR") {
        let p = PathBuf::from(override_dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let beside_exe = exe_dir.join("assets");
        if beside_exe.is_dir() {
            return Some(beside_exe);
        }
        if let Some(found) = find_verified_assets_in_ancestors(exe_dir) {
            return Some(found);
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let cwd_assets = cwd.join("assets");
        if cwd_assets.is_dir() {
            return Some(cwd_assets);
        }
        if let Some(found) = find_verified_assets_in_ancestors(&cwd) {
            return Some(found);
        }
    }
    #[cfg(debug_assertions)]
    {
        let ws_assets = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .map(|r| r.join("assets"));
        if let Some(p) = ws_assets
            && p.is_dir()
        {
            return Some(p);
        }
    }
    None
}

/// Walks up to 6 ancestor directories looking for a verified Deskr `assets/` directory.
#[must_use]
pub(crate) fn find_verified_assets_in_ancestors(start: &Path) -> Option<PathBuf> {
    for ancestor in start.ancestors().skip(1).take(6) {
        let cand = ancestor.join("assets");
        if cand.join("wallpapers").join("manifest.json").is_file() {
            return Some(cand);
        }
    }
    None
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
