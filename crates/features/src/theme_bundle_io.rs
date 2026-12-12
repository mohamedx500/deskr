//! Helper I/O for `.deskrtheme` cursor-pack bundling and per-box revert snapshots (`M2.4`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use deskr_core::{
    BUILTIN_VECTOR_PACK_ID, BoxAppearance, Config, CursorPackManifest, DESKRTHEME_EXTENSION,
    DeskrThemeBundle, DesktopDocument, THEME_MANIFEST_SCHEMA_VERSION, ThemeManifest, WallpaperMode,
    validate_contained_path, validate_safe_asset_id,
};
use deskr_platform::PlatformError;

use crate::FeatureError;

const REVERT_BOXES_FILE: &str = "last_revert_boxes.json";

pub(crate) fn collect_custom_cursor_pack_entries(
    cfg: &Config,
    themes_dir: &Path,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    if !cfg.cursors.enabled || cfg.cursors.active_pack == BUILTIN_VECTOR_PACK_ID {
        return Vec::new();
    }
    let Some(data_dir) = themes_dir.parent() else {
        return Vec::new();
    };
    let cursors_root = data_dir.join("cursors");
    let pack_dir =
        crate::asset_library::resolve_cursor_pack_dir(&cfg.cursors.active_pack, &cursors_root)
            .unwrap_or_else(|| cursors_root.join(&cfg.cursors.active_pack));
    let Ok(toml_raw) = fs::read_to_string(pack_dir.join("pack.toml")) else {
        return Vec::new();
    };
    let Ok(pack_manifest) = CursorPackManifest::parse_and_validate(&toml_raw) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    let prefix = format!("cursors/{}", pack_manifest.id);
    let toml_key = format!("{prefix}/pack.toml");
    files.insert(toml_key.clone(), toml_raw.into_bytes());
    entries.push(toml_key);
    for rel_file in pack_manifest.roles.values() {
        let key = format!("{prefix}/{rel_file}");
        if !files.contains_key(&key)
            && let Ok(bytes) = fs::read(pack_dir.join(rel_file))
            && bytes.len() <= 2 * 1024 * 1024
        {
            files.insert(key.clone(), bytes);
            entries.push(key);
        }
    }
    entries
}

pub(crate) fn install_bundled_cursor_pack(
    bundle: &DeskrThemeBundle,
    themes_dir: &Path,
) -> Result<(), FeatureError> {
    if bundle.manifest.cursor_pack_files.is_empty() {
        return Ok(());
    }
    let Some(data_dir) = themes_dir.parent() else {
        return Ok(());
    };
    let prefix = format!("cursors/{}/", bundle.manifest.cursor_pack_id);
    let toml_key = format!("{prefix}pack.toml");
    let Some(toml_bytes) = bundle.files.get(&toml_key) else {
        return Ok(());
    };
    let toml_str = std::str::from_utf8(toml_bytes)
        .map_err(|_| PlatformError::OperationFailed("bundled cursor pack.toml not UTF-8".into()))?;
    let pack_manifest = CursorPackManifest::parse_and_validate(toml_str)?;
    validate_safe_asset_id(&pack_manifest.id)?;
    let dst_dir = data_dir.join("cursors").join(&pack_manifest.id);
    fs::create_dir_all(&dst_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("mkdir {}: {e}", dst_dir.display())))?;
    for rel in &bundle.manifest.cursor_pack_files {
        if let Some(sub) = rel.strip_prefix(&prefix)
            && let Some(bytes) = bundle.files.get(rel)
        {
            let target = validate_contained_path(&dst_dir, sub)?;
            fs::write(&target, bytes).map_err(|e| {
                PlatformError::OperationFailed(format!("write cursor asset {sub}: {e}"))
            })?;
        }
    }
    Ok(())
}

pub(crate) fn save_revert_box_appearances(
    doc: &DesktopDocument,
    themes_dir: &Path,
) -> Result<(), FeatureError> {
    let path = themes_dir.join(REVERT_BOXES_FILE);
    if path.is_file() {
        return Ok(());
    }
    let map: BTreeMap<u64, BoxAppearance> = doc
        .state()
        .boxes
        .iter()
        .map(|b| {
            (
                b.id.0,
                BoxAppearance {
                    title_visibility: b.title_visibility,
                    opacity: b.opacity,
                    away_opacity: b.away_opacity,
                    color_rgb: b.color_rgb,
                    title_font_family: b.title_font_family.clone(),
                    title_font_size_dip: b.title_font_size_dip,
                    auto_rollup: b.auto_rollup,
                },
            )
        })
        .collect();
    let json = serde_json::to_vec(&map)
        .map_err(|e| PlatformError::OperationFailed(format!("encode revert boxes: {e}")))?;
    fs::write(&path, &json)
        .map_err(|e| PlatformError::OperationFailed(format!("save revert boxes: {e}")))?;
    Ok(())
}

pub(crate) fn restore_revert_box_appearances(
    doc: &mut DesktopDocument,
    default_app: &BoxAppearance,
    themes_dir: &Path,
) {
    let path = themes_dir.join(REVERT_BOXES_FILE);
    let saved: BTreeMap<u64, BoxAppearance> = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let box_ids: Vec<_> = doc.state().boxes.iter().map(|b| b.id).collect();
    for id in box_ids {
        let app = saved.get(&id.0).unwrap_or(default_app).clone();
        let _ = doc.update_box_appearance(id, app);
    }
    let _ = fs::remove_file(&path);
}

pub(crate) fn collect_theme_dir(dir: &Path, out: &mut Vec<ThemeManifest>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let p = entry.path();
        if p.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(DESKRTHEME_EXTENSION))
        {
            match fs::read(&p)
                .ok()
                .and_then(|b| DeskrThemeBundle::from_zip_bytes(&b).ok())
            {
                Some(bundle) if !out.iter().any(|m| m.id == bundle.manifest.id) => {
                    out.push(bundle.manifest);
                }
                None => {
                    tracing::warn!(path = %p.display(), "skipping corrupt .deskrtheme bundle");
                }
                _ => {}
            }
        }
    }
}

pub(crate) fn unpack_bundle_assets(
    bundle: &DeskrThemeBundle,
    themes_dir: &Path,
) -> Result<(), FeatureError> {
    validate_safe_asset_id(&bundle.manifest.id)?;
    let unpack_root = themes_dir.join("unpacked").join(&bundle.manifest.id);
    fs::create_dir_all(&unpack_root).map_err(|e| {
        PlatformError::OperationFailed(format!("mkdir {}: {e}", unpack_root.display()))
    })?;
    for (rel, bytes) in &bundle.files {
        let target = validate_contained_path(&unpack_root, rel)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                PlatformError::OperationFailed(format!("mkdir {}: {e}", parent.display()))
            })?;
        }
        fs::write(&target, bytes).map_err(|e| {
            PlatformError::OperationFailed(format!("unpack {}: {e}", target.display()))
        })?;
    }
    Ok(())
}

fn should_clear_unpacked_theme_wallpaper(
    m: &ThemeManifest,
    cfg: &Config,
    themes_dir: &Path,
) -> bool {
    if m.wallpaper_entry.is_some() {
        return false;
    }
    let Some(cur) = cfg.wallpaper.default_image.as_deref() else {
        return false;
    };
    let p = Path::new(cur);
    p.starts_with(themes_dir.join("unpacked"))
        || deskr_core::resolve_bundled_assets_dir()
            .is_some_and(|a| p.starts_with(a.join("wallpapers")))
}

/// Extracts perceptual OKLab accent & light/dark mode from the active wallpaper into `cfg`.
pub fn apply_auto_adaptive_wallpaper_theme(
    cfg: &mut Config,
    mgr: &dyn deskr_platform::PersonalizationManager,
) -> Result<bool, FeatureError> {
    let Some(ref wp_str) = cfg.wallpaper.default_image else {
        return Ok(false);
    };
    let path = Path::new(wp_str);
    if !path.is_file() {
        return Ok(false);
    }
    let extracted = mgr.extract_wallpaper_theme(path)?;
    let target_mode = if extracted.is_dark {
        deskr_core::ThemeMode::Dark
    } else {
        deskr_core::ThemeMode::Light
    };
    let changed = cfg.appearance.custom_accent_rgb != extracted.accent_rgb
        || cfg.appearance.theme_mode != target_mode
        || cfg.themes.personalization.os_accent_rgb != Some(extracted.accent_rgb)
        || cfg.themes.personalization.os_theme_mode != Some(target_mode);
    cfg.appearance.use_system_accent = false;
    cfg.appearance.custom_accent_rgb = extracted.accent_rgb;
    cfg.appearance.theme_mode = target_mode;
    cfg.themes.personalization.enabled = true;
    cfg.themes.personalization.os_accent_rgb = Some(extracted.accent_rgb);
    cfg.themes.personalization.os_theme_mode = Some(target_mode);
    Ok(changed)
}

/// Applies coordinated real Windows 11 Taskbar & Desktop Icon presets paired with each curated theme.
fn apply_curated_theme_personalization(m: &ThemeManifest, cfg: &mut Config) {
    use deskr_core::{DesktopIconStyleConfig, DesktopIconStylePreset, TaskbarStylePreset};
    let pers = &mut cfg.themes.personalization;
    pers.os_theme_mode = Some(m.theme_mode);
    pers.os_accent_rgb = (!m.use_system_accent).then_some(m.accent_rgb);
    pers.auto_match_wallpaper_accent = false;
    let paired = match m.id.as_str() {
        "abyfjorden_night" => Some((
            TaskbarStylePreset::AcrylicBlack,
            DesktopIconStylePreset::AppleStyle,
        )),
        "kiruna_aurora" => Some((
            TaskbarStylePreset::AcrylicAccented,
            DesktopIconStylePreset::AppleStyle,
        )),
        "ocean_calm" => Some((
            TaskbarStylePreset::WindowGlass,
            DesktopIconStylePreset::SamsungStyle,
        )),
        "pastel_horizon" => Some((
            TaskbarStylePreset::AcrylicWhite,
            DesktopIconStylePreset::AppleStyle,
        )),
        "midnight_drive" => Some((
            TaskbarStylePreset::DockLike,
            DesktopIconStylePreset::AppleStyle,
        )),
        "obsidian_monolith" => Some((
            TaskbarStylePreset::Matter,
            DesktopIconStylePreset::SamsungStyle,
        )),
        "nordic_minimal" => Some((
            TaskbarStylePreset::TransparentWhite,
            DesktopIconStylePreset::CircularStyle,
        )),
        "desert_amber" => Some((
            TaskbarStylePreset::Squircle,
            DesktopIconStylePreset::SamsungStyle,
        )),
        _ => None,
    };
    if let Some((tb, icon_preset)) = paired {
        pers.taskbar_style = tb;
        pers.desktop_icon_style = DesktopIconStyleConfig::defaults_for_preset(icon_preset);
    }
}

pub(crate) fn build_export_manifest(
    cfg: &Config,
    id: &str,
    wp_entry: Option<String>,
    cursor_pack_files: Vec<String>,
) -> ThemeManifest {
    ThemeManifest {
        schema_version: THEME_MANIFEST_SCHEMA_VERSION,
        id: id.to_owned(),
        name: format!("Exported ({id})"),
        author: "deskr".to_owned(),
        license: "MIT OR Apache-2.0".to_owned(),
        theme_mode: cfg.appearance.theme_mode,
        use_system_accent: cfg.appearance.use_system_accent,
        accent_rgb: cfg.appearance.custom_accent_rgb,
        frosted_glass_enabled: cfg.appearance.frosted_glass_enabled,
        box_appearance: cfg.appearance.default_box_appearance(),
        wallpaper_fit: cfg.wallpaper.fit,
        wallpaper_bg_rgb: cfg.wallpaper.background_rgb,
        wallpaper_entry: wp_entry,
        cursor_enabled: cfg.cursors.enabled,
        cursor_pack_id: cfg.cursors.active_pack.clone(),
        cursor_size_px: cfg.cursors.size_px,
        cursor_pack_files,
        icon_pack_id: None,
        preview_entry: "preview.svg".to_owned(),
        personalization: cfg
            .themes
            .personalization
            .enabled
            .then(|| cfg.themes.personalization.clone()),
    }
}

pub(crate) fn apply_manifest_to_config_and_doc(
    m: &ThemeManifest,
    cfg: &mut Config,
    doc: &mut DesktopDocument,
    themes_dir: &Path,
) {
    cfg.appearance.theme_mode = m.theme_mode;
    cfg.appearance.use_system_accent = m.use_system_accent;
    cfg.appearance.custom_accent_rgb = m.accent_rgb;
    cfg.appearance.frosted_glass_enabled = m.frosted_glass_enabled;
    cfg.appearance.default_box_opacity = m.box_appearance.opacity;
    cfg.appearance.default_away_opacity = m.box_appearance.away_opacity;
    cfg.appearance.default_box_color_rgb = m.box_appearance.color_rgb;
    cfg.appearance.title_visibility = m.box_appearance.title_visibility;
    cfg.wallpaper.fit = m.wallpaper_fit;
    cfg.wallpaper.background_rgb = m.wallpaper_bg_rgb;
    if let Some(ref wp_rel) = m.wallpaper_entry {
        let unpacked = themes_dir.join("unpacked").join(&m.id).join(wp_rel);
        let resolved = if unpacked.is_file() {
            Some(unpacked)
        } else {
            deskr_core::resolve_bundled_assets_dir()
                .map(|a| a.join(wp_rel))
                .filter(|p| p.is_file())
        };
        if let Some(wp_file) = resolved {
            cfg.wallpaper.mode = WallpaperMode::StaticPerMonitor;
            cfg.wallpaper.default_image = Some(wp_file.to_string_lossy().into_owned());
        }
    } else if should_clear_unpacked_theme_wallpaper(m, cfg, themes_dir) {
        cfg.wallpaper.mode = WallpaperMode::Disabled;
        cfg.wallpaper.default_image = None;
    }
    cfg.cursors.enabled = m.cursor_enabled;
    cfg.cursors.active_pack = m.cursor_pack_id.clone();
    cfg.cursors.size_px = m.cursor_size_px;
    if let Some(ref pers) = m.personalization {
        // ADR-0010 opt-in invariant: an untrusted .deskrtheme never enables personalization on its own.
        let was_enabled = cfg.themes.personalization.enabled;
        cfg.themes.personalization = pers.clone();
        cfg.themes.personalization.enabled = was_enabled;
    } else if cfg.themes.personalization.enabled {
        apply_curated_theme_personalization(m, cfg);
    }
    cfg.themes.active_theme_id = Some(m.id.clone());

    let box_ids: Vec<_> = doc.state().boxes.iter().map(|b| b.id).collect();
    for id in box_ids {
        let _ = doc.update_box_appearance(id, m.box_appearance.clone());
    }
}
