//! Serializable Control Center DTOs pairing verified Rust asset catalogs with `deskr-asset://` URLs.

use std::collections::BTreeMap;

use deskr_core::{Config, StoragePaths, ThemeManifest, ThemeMode, builtin_theme_manifests};
use deskr_features::asset_library::{
    curated_theme_library, discover_cursor_pack_library, discover_wallpaper_library_merged,
    resolve_theme_wallpaper_path,
};
use deskr_features::i18n::LocaleCatalog;
use deskr_features::theme_engine::list_available_themes;
use deskr_ipc::{
    BoxDetailsInfo, BoxSummary, CursorStatusInfo, DiagnosticsInfo, HostStatusInfo, SnapshotSummary,
    ThemeStatusInfo, WallpaperStatusInfo, WidgetStatusInfo,
};
use deskr_platform::OsVisualPreferences;
use serde::Serialize;

use crate::args::LaunchTarget;
use crate::asset_protocol::asset_url_for_path;

/// OS accessibility and visual preferences sent to the frontend theme system.
#[derive(Debug, Clone, Serialize)]
pub struct OsVisualPrefsDto {
    pub dark_mode: bool,
    pub high_contrast: bool,
    pub transparency_enabled: bool,
    pub reduced_motion: bool,
    pub accent_rgb: u32,
    pub text_scale_factor: f32,
}

impl From<OsVisualPreferences> for OsVisualPrefsDto {
    fn from(p: OsVisualPreferences) -> Self {
        Self {
            dark_mode: p.dark_mode,
            high_contrast: p.high_contrast,
            transparency_enabled: p.transparency_enabled,
            reduced_motion: p.reduce_animations,
            accent_rgb: p.accent_rgb,
            text_scale_factor: p.text_scale_factor,
        }
    }
}

/// Verified wallpaper entry with pre-generated thumbnail URL and full licensing provenance.
#[derive(Debug, Clone, Serialize)]
pub struct WallpaperDto {
    pub id: String,
    pub title: String,
    pub path: String,
    pub thumb_url: Option<String>,
    pub image_url: Option<String>,
    pub author: String,
    pub source_url: String,
    pub license: String,
    pub license_url: String,
    pub attribution: String,
    pub width: u32,
    pub height: u32,
    pub tone: String,
    pub night_pair_path: Option<String>,
    pub is_user_asset: bool,
}

/// Verified external cursor pack entry with crisp Win32-rendered preview strip URL.
#[derive(Debug, Clone, Serialize)]
pub struct CursorPackDto {
    pub id: String,
    pub name: String,
    pub author: String,
    pub license: String,
    pub license_url: String,
    pub source_url: String,
    pub attribution: String,
    pub preview_url: Option<String>,
    pub role_count: usize,
    pub roles: BTreeMap<String, String>,
    pub is_user_asset: bool,
}

/// Verified `.deskrtheme` or built-in theme entry for the Themes screen.
#[derive(Debug, Clone, Serialize)]
pub struct ThemeDto {
    pub id: String,
    pub name: String,
    pub author: String,
    pub license: String,
    pub license_url: String,
    pub source_url: String,
    pub attribution: String,
    pub theme_mode: ThemeMode,
    pub accent_rgb: u32,
    pub wallpaper_id: Option<String>,
    pub wallpaper_path: Option<String>,
    pub thumb_url: Option<String>,
    pub cursor_pack_id: String,
    pub is_builtin: bool,
    pub is_user_asset: bool,
}

/// Complete verified asset catalogs returned to the Control Center.
#[derive(Debug, Clone, Serialize)]
pub struct AssetCatalogsDto {
    pub wallpapers: Vec<WallpaperDto>,
    pub cursor_packs: Vec<CursorPackDto>,
    pub themes: Vec<ThemeDto>,
}

/// Locale payload combining `locales/{en,ar}.toml` with its layout direction.
#[derive(Debug, Clone, Serialize)]
pub struct LocaleBundleDto {
    pub locale: String,
    pub direction: &'static str,
    pub strings: LocaleCatalog,
}

/// Complete bootstrap payload for instant, zero-flicker Control Center initialization.
#[derive(Debug, Clone, Serialize)]
pub struct BootstrapStateDto {
    pub connected: bool,
    pub os_build: String,
    pub is_portable: bool,
    pub config_path: String,
    pub host_status: Option<HostStatusInfo>,
    pub config: Config,
    pub boxes: Vec<BoxSummary>,
    pub selected_box: Option<BoxDetailsInfo>,
    pub snapshots: Vec<SnapshotSummary>,
    pub diagnostics: Option<DiagnosticsInfo>,
    pub wallpaper_status: Option<WallpaperStatusInfo>,
    pub cursor_status: Option<CursorStatusInfo>,
    pub theme_status: Option<ThemeStatusInfo>,
    pub widget_status: Option<WidgetStatusInfo>,
    pub os_prefs: OsVisualPrefsDto,
    pub catalogs: AssetCatalogsDto,
    pub catalogs_ready: bool,
    pub locale_bundle: LocaleBundleDto,
    pub launch_target: LaunchTarget,
}

/// Builds the single-source-of-truth locale bundle from `deskr_features::i18n`.
#[must_use]
pub fn build_locale_bundle(locale: &str) -> LocaleBundleDto {
    let strings = LocaleCatalog::for_locale(locale);
    let direction = if strings.locale == "ar" { "rtl" } else { "ltr" };
    LocaleBundleDto {
        locale: strings.locale.clone(),
        direction,
        strings,
    }
}

/// Collects verified read-only starter + writable user asset catalogs with `deskr-asset://` URLs.
#[must_use]
pub fn build_asset_catalogs(paths: &StoragePaths) -> AssetCatalogsDto {
    let wallpapers = discover_wallpaper_library_merged(Some(&paths.user_wallpapers_dir))
        .into_iter()
        .map(|w| WallpaperDto {
            id: w.id,
            title: w.title,
            thumb_url: w
                .thumb_path
                .as_deref()
                .and_then(|p| asset_url_for_path(p, paths)),
            image_url: asset_url_for_path(&w.path, paths),
            path: w.path.to_string_lossy().into_owned(),
            author: w.author,
            source_url: w.source_url,
            license: w.license,
            license_url: w.license_url,
            attribution: w.attribution,
            width: w.width,
            height: w.height,
            tone: w.tone,
            night_pair_path: w
                .night_pair_path
                .map(|p| p.to_string_lossy().into_owned()),
            is_user_asset: w.is_user_asset,
        })
        .collect();

    let cursor_packs = discover_cursor_pack_library(&paths.cursors_dir)
        .into_iter()
        .map(|c| CursorPackDto {
            id: c.manifest.id,
            name: c.manifest.name,
            author: c.manifest.author,
            license: c.manifest.license,
            license_url: c.license_url,
            source_url: c.source_url,
            attribution: c.attribution,
            preview_url: c
                .preview_path
                .as_deref()
                .and_then(|p| asset_url_for_path(p, paths)),
            role_count: c.manifest.roles.len(),
            roles: c.manifest.roles,
            is_user_asset: c.is_user_asset,
        })
        .collect();

    let themes = build_theme_dtos(paths);
    AssetCatalogsDto {
        wallpapers,
        cursor_packs,
        themes,
    }
}

fn build_theme_dtos(paths: &StoragePaths) -> Vec<ThemeDto> {
    let builtins: Vec<String> = builtin_theme_manifests().into_iter().map(|m| m.id).collect();
    let curated = curated_theme_library();
    let mut out = Vec::new();
    for m in list_available_themes(&paths.themes_dir) {
        let curated_meta = curated.iter().find(|c| c.manifest.id == m.id);
        let wp_path = resolve_theme_wallpaper_path(&m, Some(&paths.themes_dir));
        let thumb_url = curated_meta
            .and_then(|c| c.thumb_path.as_deref())
            .and_then(|p| asset_url_for_path(p, paths))
            .or_else(|| wp_path.as_deref().and_then(|p| asset_url_for_path(p, paths)));
        let is_builtin = builtins.iter().any(|id| id == &m.id);
        out.push(theme_dto_from_manifest(
            &m,
            curated_meta,
            wp_path.map(|p| p.to_string_lossy().into_owned()),
            thumb_url,
            is_builtin,
        ));
    }
    out
}

fn theme_dto_from_manifest(
    m: &ThemeManifest,
    curated: Option<&deskr_features::asset_library::ThemeLibraryItem>,
    wallpaper_path: Option<String>,
    thumb_url: Option<String>,
    is_builtin: bool,
) -> ThemeDto {
    ThemeDto {
        id: m.id.clone(),
        name: m.name.clone(),
        author: m.author.clone(),
        license: m.license.clone(),
        license_url: curated.map_or_else(String::new, |c| c.license_url.clone()),
        source_url: curated.map_or_else(String::new, |c| c.source_url.clone()),
        attribution: curated.map_or_else(String::new, |c| c.attribution.clone()),
        theme_mode: m.theme_mode,
        accent_rgb: m.accent_rgb,
        wallpaper_id: curated.map(|c| c.wallpaper_id.clone()),
        wallpaper_path,
        thumb_url,
        cursor_pack_id: m.cursor_pack_id.clone(),
        is_builtin,
        is_user_asset: !is_builtin && curated.is_none(),
    }
}
