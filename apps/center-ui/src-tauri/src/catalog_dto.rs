//! Serializable Control Center DTOs pairing verified Rust asset catalogs with `deskr-asset://` URLs.

use std::collections::BTreeMap;

use deskr_core::{
    Config, OnlineAssetKind, StartMenuStylePreset, StoragePaths, TaskbarStylePreset, ThemeManifest,
    ThemeMode, WindowsBuildCapabilities, builtin_theme_manifests, load_shell_style_profiles,
    resolve_bundled_assets_dir, select_shell_profile,
};
use deskr_features::asset_library::{
    curated_theme_library, discover_cursor_pack_library, discover_wallpaper_library_merged,
    resolve_theme_wallpaper_path,
};
use deskr_features::asset_library_live::{
    discover_live_wallpaper_library_merged, discover_online_catalog,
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
    pub category: String,
    pub quality_tier: String,
    pub night_pair_path: Option<String>,
    pub is_user_asset: bool,
}

/// Verified looping live wallpaper entry with video, poster & thumbnail URLs.
#[derive(Debug, Clone, Serialize)]
pub struct LiveWallpaperDto {
    pub id: String,
    pub title: String,
    pub video_path: String,
    pub video_url: Option<String>,
    pub poster_path: Option<String>,
    pub poster_url: Option<String>,
    pub thumb_url: Option<String>,
    pub author: String,
    pub source_url: String,
    pub license: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_secs: f32,
    pub category: String,
    pub tone: String,
    pub is_user_asset: bool,
}

/// Verified on-demand online catalog entry with local WebP preview URL and install status.
#[derive(Debug, Clone, Serialize)]
pub struct OnlineCatalogDto {
    pub id: String,
    pub kind: OnlineAssetKind,
    pub title: String,
    pub category: String,
    pub quality_tier: String,
    pub author: String,
    pub license: String,
    pub source_url: String,
    pub preview_url: Option<String>,
    pub expected_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub fps: Option<u32>,
    pub duration_secs: Option<f32>,
    pub installed: bool,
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
    pub paired_taskbar_style: Option<String>,
    pub paired_icon_style: Option<String>,
    pub is_builtin: bool,
    pub is_user_asset: bool,
}

/// Build-gated Windows 11 XAML Taskbar or Start Menu preset metadata from `profiles.json`.
#[derive(Debug, Clone, Serialize)]
pub struct ShellPresetMetaDto {
    pub id: String,
    pub name_en: String,
    pub name_ar: String,
    pub desc_en: String,
    pub desc_ar: String,
    pub supports_custom_tint: bool,
    pub supports_custom_opacity: bool,
}

/// Complete verified asset catalogs returned to the Control Center.
#[derive(Debug, Clone, Serialize)]
pub struct AssetCatalogsDto {
    pub wallpapers: Vec<WallpaperDto>,
    pub live_wallpapers: Vec<LiveWallpaperDto>,
    pub cursor_packs: Vec<CursorPackDto>,
    pub themes: Vec<ThemeDto>,
    pub online_catalog: Vec<OnlineCatalogDto>,
}

/// Locale payload combining `locales/{en,ar}.toml` with its layout direction.
#[derive(Debug, Clone, Serialize)]
pub struct LocaleBundleDto {
    pub locale: String,
    pub direction: &'static str,
    pub strings: LocaleCatalog,
}

/// Runtime Windows OS compatibility & Microsoft Store packaging metadata.
#[derive(Debug, Clone, Serialize)]
pub struct OsCompatDto {
    pub os_build_number: u32,
    pub tier_label: String,
    pub supports_desktop_boxes: bool,
    pub supports_xaml_taskbar: bool,
    pub supports_xaml_start_menu: bool,
    pub supports_win11_taskbar_alignment: bool,
    pub supports_win11_modern_context_menu: bool,
    pub supports_start_folder_morph: bool,
    pub xaml_unsupported_notice: Option<String>,
    pub is_store_packaged: bool,
    pub package_family_name: Option<String>,
    pub is_elevated: bool,
}

/// Authoritative live OS startup status reconciled with Windows Task Manager -> Startup apps.
#[derive(Debug, Clone, Serialize)]
pub struct AutostartStatusDto {
    pub enabled: bool,
    pub disabled_by_user: bool,
    pub disabled_by_policy: bool,
    pub backend: String,
}

/// Complete bootstrap payload for instant, zero-flicker Control Center initialization.
#[derive(Debug, Clone, Serialize)]
pub struct BootstrapStateDto {
    pub connected: bool,
    pub engine_starting: bool,
    pub os_build: String,
    pub os_build_number: u32,
    pub os_compat: OsCompatDto,
    pub autostart_status: AutostartStatusDto,
    pub is_portable: bool,
    pub config_path: String,
    pub data_dir: String,
    pub logs_dir: String,
    pub last_host_error: Option<String>,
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
    pub taskbar_presets: Vec<ShellPresetMetaDto>,
    pub start_menu_presets: Vec<ShellPresetMetaDto>,
    pub locale_bundle: LocaleBundleDto,
    pub launch_target: LaunchTarget,
}

/// Loads build-gated Taskbar and Start Menu preset catalogs from external `profiles.json`.
#[must_use]
pub fn build_shell_preset_catalogs(
    paths: &StoragePaths,
    os_build_number: u32,
) -> (Vec<ShellPresetMetaDto>, Vec<ShellPresetMetaDto>) {
    let caps = WindowsBuildCapabilities::from_build_number(os_build_number);
    if !caps.supports_xaml_taskbar && !caps.supports_xaml_start_menu {
        let initial = |desc_en: &str, desc_ar: &str| {
            vec![ShellPresetMetaDto {
                id: "initial_setting".to_owned(),
                name_en: "Initial Setting".to_owned(),
                name_ar: "الإعداد الافتراضي".to_owned(),
                desc_en: desc_en.to_owned(),
                desc_ar: desc_ar.to_owned(),
                supports_custom_tint: false,
                supports_custom_opacity: false,
            }]
        };
        return (
            initial(
                "Native Windows taskbar untouched",
                "شريط مهام ويندوز الأصلي بدون تغيير",
            ),
            initial(
                "Native Windows Start Menu untouched",
                "قائمة ابدأ الأصلية في ويندوز بدون تغيير",
            ),
        );
    }
    let bundled = resolve_bundled_assets_dir();
    if let Some(profiles) = load_shell_style_profiles(Some(&paths.root_dir), bundled.as_deref()) {
        let tb: Vec<ShellPresetMetaDto> =
            select_shell_profile(&profiles.taskbar_profiles, os_build_number)
                .map(|p| {
                    p.presets
                        .iter()
                        .map(|pr| ShellPresetMetaDto {
                            id: pr.id.clone(),
                            name_en: pr.name_en.clone(),
                            name_ar: pr.name_ar.clone(),
                            desc_en: pr.desc_en.clone(),
                            desc_ar: pr.desc_ar.clone(),
                            supports_custom_tint: pr.supports_custom_tint,
                            supports_custom_opacity: pr.supports_custom_opacity,
                        })
                        .collect()
                })
                .unwrap_or_default();
        let sm: Vec<ShellPresetMetaDto> =
            select_shell_profile(&profiles.start_menu_profiles, os_build_number)
                .map(|p| {
                    p.presets
                        .iter()
                        .map(|pr| ShellPresetMetaDto {
                            id: pr.id.clone(),
                            name_en: pr.name_en.clone(),
                            name_ar: pr.name_ar.clone(),
                            desc_en: pr.desc_en.clone(),
                            desc_ar: pr.desc_ar.clone(),
                            supports_custom_tint: pr.supports_custom_tint,
                            supports_custom_opacity: pr.supports_custom_opacity,
                        })
                        .collect()
                })
                .unwrap_or_default();
        if !tb.is_empty() && !sm.is_empty() {
            return (tb, sm);
        }
    }

    let tb_fallback = TaskbarStylePreset::ALL
        .iter()
        .map(|p| ShellPresetMetaDto {
            id: p.as_str().to_owned(),
            name_en: p.as_str().replace('_', " "),
            name_ar: p.as_str().replace('_', " "),
            desc_en: String::new(),
            desc_ar: String::new(),
            supports_custom_tint: *p != TaskbarStylePreset::InitialSetting,
            supports_custom_opacity: *p != TaskbarStylePreset::InitialSetting,
        })
        .collect();
    let sm_fallback = StartMenuStylePreset::for_windows_build(os_build_number)
        .iter()
        .map(|p| ShellPresetMetaDto {
            id: p.as_str().to_owned(),
            name_en: p.as_str().replace('_', " "),
            name_ar: p.as_str().replace('_', " "),
            desc_en: String::new(),
            desc_ar: String::new(),
            supports_custom_tint: *p != StartMenuStylePreset::InitialSetting,
            supports_custom_opacity: *p != StartMenuStylePreset::InitialSetting,
        })
        .collect();
    (tb_fallback, sm_fallback)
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
    let wallpapers: Vec<WallpaperDto> =
        discover_wallpaper_library_merged(Some(&paths.user_wallpapers_dir))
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
                category: w.category,
                quality_tier: w.quality_tier,
                night_pair_path: w.night_pair_path.map(|p| p.to_string_lossy().into_owned()),
                is_user_asset: w.is_user_asset,
            })
            .collect();

    let live_wallpapers: Vec<LiveWallpaperDto> =
        discover_live_wallpaper_library_merged(Some(&paths.user_live_wallpapers_dir))
            .into_iter()
            .map(|l| LiveWallpaperDto {
                id: l.id,
                title: l.title,
                video_url: asset_url_for_path(&l.video_path, paths),
                video_path: l.video_path.to_string_lossy().into_owned(),
                poster_url: l
                    .poster_path
                    .as_deref()
                    .and_then(|p| asset_url_for_path(p, paths)),
                poster_path: l.poster_path.map(|p| p.to_string_lossy().into_owned()),
                thumb_url: l
                    .thumb_path
                    .as_deref()
                    .and_then(|p| asset_url_for_path(p, paths)),
                author: l.author,
                source_url: l.source_url,
                license: l.license,
                width: l.width,
                height: l.height,
                fps: u32::from(l.fps),
                duration_secs: l.duration_ms as f32 / 1000.0,
                category: l.category,
                tone: l.tone,
                is_user_asset: l.is_user_asset,
            })
            .collect();

    let cursor_packs: Vec<CursorPackDto> = discover_cursor_pack_library(&paths.cursors_dir)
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

    let online_catalog = discover_online_catalog()
        .into_iter()
        .map(|item| {
            let e = item.entry;
            let installed = match e.kind {
                OnlineAssetKind::Wallpaper => wallpapers.iter().any(|w| w.id == e.id),
                OnlineAssetKind::LiveWallpaper => live_wallpapers.iter().any(|l| l.id == e.id),
                OnlineAssetKind::CursorPack => cursor_packs.iter().any(|c| c.id == e.id),
            };
            OnlineCatalogDto {
                id: e.id,
                kind: e.kind,
                title: e.title,
                category: e.category,
                quality_tier: e.quality_tier,
                author: e.author,
                license: e.license,
                source_url: e.source_url,
                preview_url: item
                    .local_preview_path
                    .as_deref()
                    .and_then(|p| asset_url_for_path(p, paths)),
                expected_bytes: e.file_size_bytes,
                width: e.width,
                height: e.height,
                fps: (e.kind == OnlineAssetKind::LiveWallpaper).then_some(30),
                duration_secs: None,
                installed,
            }
        })
        .collect();

    let themes = build_theme_dtos(paths);
    AssetCatalogsDto {
        wallpapers,
        live_wallpapers,
        cursor_packs,
        themes,
        online_catalog,
    }
}

fn build_theme_dtos(paths: &StoragePaths) -> Vec<ThemeDto> {
    let builtins: Vec<String> = builtin_theme_manifests()
        .into_iter()
        .map(|m| m.id)
        .collect();
    let curated = curated_theme_library();
    let mut out = Vec::new();
    for m in list_available_themes(&paths.themes_dir) {
        let curated_meta = curated.iter().find(|c| c.manifest.id == m.id);
        let wp_path = resolve_theme_wallpaper_path(&m, Some(&paths.themes_dir));
        let thumb_url = curated_meta
            .and_then(|c| c.thumb_path.as_deref())
            .and_then(|p| asset_url_for_path(p, paths))
            .or_else(|| {
                wp_path
                    .as_deref()
                    .and_then(|p| asset_url_for_path(p, paths))
            });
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
    let (paired_tb, paired_icon) = curated_theme_pairings(&m.id);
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
        paired_taskbar_style: paired_tb.map(str::to_owned),
        paired_icon_style: paired_icon.map(str::to_owned),
        is_builtin,
        is_user_asset: !is_builtin && curated.is_none(),
    }
}

fn curated_theme_pairings(theme_id: &str) -> (Option<&'static str>, Option<&'static str>) {
    match theme_id {
        "abyfjorden_night" => (Some("acrylic_black"), Some("apple_style")),
        "kiruna_aurora" => (Some("acrylic_accented"), Some("apple_style")),
        "ocean_calm" => (Some("window_glass"), Some("samsung_style")),
        "pastel_horizon" => (Some("acrylic_white"), Some("apple_style")),
        "midnight_drive" => (Some("dock_like"), Some("apple_style")),
        "obsidian_monolith" => (Some("matter"), Some("samsung_style")),
        "nordic_minimal" => (Some("transparent_white"), Some("circular_style")),
        "desert_amber" => (Some("squircle"), Some("samsung_style")),
        _ => (None, None),
    }
}
