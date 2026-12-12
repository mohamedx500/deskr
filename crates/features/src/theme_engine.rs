//! `.deskrtheme` bundle import/export, one-click apply/revert, and journaled personalization (`M2.4`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use deskr_anim::SpringParams;
use deskr_core::{
    Config, DESKRTHEME_EXTENSION, DeskrThemeBundle, DesktopDocument, PersonalizationConfig,
    StateJournal, ThemeManifest, builtin_theme_manifests, generate_theme_preview_svg,
};
use deskr_platform::{JournalStore, PersonalizationManager, PlatformError};
use deskr_ui_kit::LayoutDirection;

use crate::theme_bundle_io::{
    apply_manifest_to_config_and_doc, build_export_manifest, collect_custom_cursor_pack_entries,
    collect_theme_dir, install_bundled_cursor_pack, restore_revert_box_appearances,
    save_revert_box_appearances, unpack_bundle_assets,
};
use crate::{Feature, FeatureError, FeatureId, FeatureManifest, FeatureState};

const REVERT_SNAPSHOT_FILE: &str = "last_revert_config.toml";

/// Lists built-in, curated library, and installed `.deskrtheme` manifests under `themes_dir`.
#[must_use]
pub fn list_available_themes(themes_dir: &Path) -> Vec<ThemeManifest> {
    let mut out: Vec<ThemeManifest> = builtin_theme_manifests().into_iter().collect();
    for lib_m in crate::asset_library::curated_library_themes() {
        if !out.iter().any(|m| m.id == lib_m.id) {
            out.push(lib_m);
        }
    }
    let mut scan_dirs = Vec::new();
    if let Some(data_root) = themes_dir.parent() {
        let modern = data_root.join("assets").join("themes");
        if modern != themes_dir && modern.is_dir() {
            scan_dirs.push(modern);
        }
    }
    if themes_dir.is_dir() {
        scan_dirs.push(themes_dir.to_path_buf());
    }
    for dir in scan_dirs {
        collect_theme_dir(&dir, &mut out);
    }
    out
}

/// Returns `true` if a one-click pre-theme revert snapshot exists on disk.
#[must_use]
pub fn can_revert_theme(themes_dir: &Path) -> bool {
    themes_dir.join(REVERT_SNAPSHOT_FILE).is_file()
}

/// Validates and imports a `.deskrtheme` bundle file into `themes_dir`.
pub fn import_deskrtheme_file(
    src_path: &Path,
    themes_dir: &Path,
) -> Result<ThemeManifest, FeatureError> {
    let raw = fs::read(src_path)
        .map_err(|e| PlatformError::OperationFailed(format!("read {}: {e}", src_path.display())))?;
    let bundle = DeskrThemeBundle::from_zip_bytes(&raw)?;
    fs::create_dir_all(themes_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("mkdir themes: {e}")))?;
    let dst = themes_dir.join(format!("{}.{DESKRTHEME_EXTENSION}", bundle.manifest.id));
    fs::write(&dst, &raw)
        .map_err(|e| PlatformError::OperationFailed(format!("save {}: {e}", dst.display())))?;
    unpack_bundle_assets(&bundle, themes_dir)?;
    install_bundled_cursor_pack(&bundle, themes_dir)?;
    Ok(bundle.manifest)
}

/// Exports the current active visual configuration into a `.deskrtheme` bundle file.
pub fn export_deskrtheme_file(
    cfg: &Config,
    themes_dir: &Path,
    out_path: Option<&Path>,
) -> Result<PathBuf, FeatureError> {
    let id = cfg
        .themes
        .active_theme_id
        .clone()
        .unwrap_or_else(|| "custom_export".to_owned());
    let mut files = BTreeMap::new();
    let mut wp_entry = None;
    if let Some(ref wp_str) = cfg.wallpaper.default_image {
        let wp_path = Path::new(wp_str);
        if let Ok(bytes) = fs::read(wp_path)
            && bytes.len() <= 8 * 1024 * 1024
        {
            let ext = wp_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("png");
            let rel = format!("wallpaper/background.{ext}");
            files.insert(rel.clone(), bytes);
            wp_entry = Some(rel);
        }
    }
    let cursor_pack_files = collect_custom_cursor_pack_entries(cfg, themes_dir, &mut files);
    let manifest = build_export_manifest(cfg, &id, wp_entry, cursor_pack_files);
    files.insert(
        "preview.svg".to_owned(),
        generate_theme_preview_svg(&manifest),
    );
    let zip_bytes = DeskrThemeBundle { manifest, files }.to_zip_bytes()?;
    let dst = match out_path {
        Some(p) => p.to_path_buf(),
        None => themes_dir
            .join("exports")
            .join(format!("{id}.{DESKRTHEME_EXTENSION}")),
    };
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| PlatformError::OperationFailed(format!("mkdir export: {e}")))?;
    }
    fs::write(&dst, &zip_bytes)
        .map_err(|e| PlatformError::OperationFailed(format!("write {}: {e}", dst.display())))?;
    Ok(dst)
}

/// Applies a built-in or installed theme in one click, snapshotting `cfg` for one-click revert.
pub fn apply_theme_by_id(
    theme_id: &str,
    cfg: &mut Config,
    doc: &mut DesktopDocument,
    themes_dir: &Path,
) -> Result<ThemeManifest, FeatureError> {
    let themes = list_available_themes(themes_dir);
    let manifest = themes
        .into_iter()
        .find(|m| m.id == theme_id)
        .ok_or_else(|| PlatformError::OperationFailed(format!("unknown theme id '{theme_id}'")))?;
    fs::create_dir_all(themes_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("mkdir themes: {e}")))?;
    let revert_path = themes_dir.join(REVERT_SNAPSHOT_FILE);
    if !revert_path.is_file() {
        let prev_toml = cfg.to_toml_string()?;
        fs::write(&revert_path, prev_toml.as_bytes())
            .map_err(|e| PlatformError::OperationFailed(format!("save revert config: {e}")))?;
        save_revert_box_appearances(doc, themes_dir)?;
    }
    apply_manifest_to_config_and_doc(&manifest, cfg, doc, themes_dir);
    Ok(manifest)
}

/// Reverts `cfg` and box appearances to the pre-theme snapshot saved before `apply_theme_by_id`.
pub fn revert_last_theme(
    cfg: &mut Config,
    doc: &mut DesktopDocument,
    themes_dir: &Path,
) -> Result<bool, FeatureError> {
    let revert_path = themes_dir.join(REVERT_SNAPSHOT_FILE);
    let Ok(raw) = fs::read_to_string(&revert_path) else {
        return Ok(false);
    };
    let restored = Config::parse_and_validate(&raw)?;
    let box_app = restored.appearance.default_box_appearance();
    *cfg = restored;
    restore_revert_box_appearances(doc, &box_app, themes_dir);
    let _ = fs::remove_file(&revert_path);
    Ok(true)
}

pub use crate::theme_bundle_io::apply_auto_adaptive_wallpaper_theme;

/// Restores `journal.personalization` when `modified_by_deskr == true` and persists the journal.
pub fn restore_journaled_personalization(
    mgr: &mut dyn PersonalizationManager,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<bool, FeatureError> {
    if let Some(ref mut snap) = journal.personalization
        && snap.modified_by_deskr
    {
        mgr.restore_snapshot(snap)?;
        snap.modified_by_deskr = false;
        journal_store.save(journal)?;
        return Ok(true);
    }
    Ok(false)
}

/// Coordinator implementing [`Feature`] for themes & user-mode personalization (`M2.4`).
#[derive(Debug)]
pub struct ThemeEngine {
    manifest: FeatureManifest,
    state: FeatureState,
    applied_pers: Option<PersonalizationConfig>,
}

impl Default for ThemeEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ThemeEngine {
    /// Creates an uninitialized disabled theme/personalization engine (`0` resources).
    #[must_use]
    pub fn new() -> Self {
        Self {
            manifest: FeatureManifest {
                id: FeatureId("deskr.themes".to_owned()),
                motion: SpringParams::default(),
                direction: LayoutDirection::Ltr,
            },
            state: FeatureState::Disabled,
            applied_pers: None,
        }
    }

    /// Synchronizes user-mode personalization via `mgr`, journaling baseline BEFORE any write.
    pub fn sync_personalization(
        &mut self,
        cfg: &PersonalizationConfig,
        safe_mode: bool,
        mgr: &mut dyn PersonalizationManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        if !cfg.enabled || safe_mode {
            let was = self.state != FeatureState::Disabled;
            self.state = FeatureState::Disabled;
            self.applied_pers = None;
            let rest = restore_journaled_personalization(mgr, journal_store, journal)?;
            return Ok(was || rest);
        }
        if self.applied_pers.as_ref() == Some(cfg) {
            return Ok(false);
        }
        let prev_os = self.applied_pers.as_ref().map(os_registry_fields);
        let next_os = os_registry_fields(cfg);
        if prev_os == Some(next_os) || (prev_os.is_none() && next_os == EMPTY_OS_FIELDS) {
            self.applied_pers = Some(cfg.clone());
            self.state = FeatureState::Enabled;
            return Ok(false);
        }
        if !journal
            .personalization
            .as_ref()
            .is_some_and(|p| p.modified_by_deskr)
        {
            let mut snap = mgr.capture_snapshot()?;
            snap.modified_fields_tracked = true;
            snap.modified_by_deskr = true;
            journal.personalization = Some(snap);
        }
        if let Some(ref mut snap) = journal.personalization {
            snap.modified_fields_tracked = true;
            snap.modified_taskbar_al |= cfg.taskbar_alignment.is_some();
            snap.modified_auto_hide |= cfg.taskbar_auto_hide.is_some();
            snap.modified_transparency |= cfg.taskbar_transparency.is_some();
            snap.modified_icon_size |= cfg.desktop_icon_size_px.is_some();
            snap.modified_icon_spacing |= cfg.desktop_icon_spacing_px.is_some();
            snap.modified_os_theme |= cfg.os_theme_mode.is_some();
            snap.modified_os_accent |= cfg.os_accent_rgb.is_some();
            journal_store.save(journal)?;
        }
        mgr.apply_personalization(cfg)?;
        self.applied_pers = Some(cfg.clone());
        self.state = FeatureState::Enabled;
        Ok(true)
    }

    /// Resets cached state after external `--restore-defaults`.
    pub fn reset_applied(&mut self) {
        self.state = FeatureState::Disabled;
        self.applied_pers = None;
    }
}

type OsRegistryTuple = (
    Option<deskr_core::TaskbarAlignment>,
    Option<bool>,
    Option<bool>,
    Option<u16>,
    Option<i16>,
    Option<deskr_core::ThemeMode>,
    Option<u32>,
);
const EMPTY_OS_FIELDS: OsRegistryTuple = (None, None, None, None, None, None, None);

fn os_registry_fields(c: &PersonalizationConfig) -> OsRegistryTuple {
    (
        c.taskbar_alignment,
        c.taskbar_auto_hide,
        c.taskbar_transparency,
        c.desktop_icon_size_px,
        c.desktop_icon_spacing_px,
        c.os_theme_mode,
        c.os_accent_rgb,
    )
}

impl Feature for ThemeEngine {
    fn manifest(&self) -> &FeatureManifest {
        &self.manifest
    }
    fn init(&mut self) -> Result<(), FeatureError> {
        Ok(())
    }
    fn enable(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Enabled;
        Ok(())
    }
    fn disable(&mut self) -> Result<(), FeatureError> {
        self.reset_applied();
        Ok(())
    }
    fn suspend(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Suspended;
        Ok(())
    }
    fn resume(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Enabled;
        Ok(())
    }
}

#[cfg(test)]
#[path = "theme_engine_tests.rs"]
mod tests;
