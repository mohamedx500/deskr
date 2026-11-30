//! Helper I/O for `.deskrtheme` cursor-pack bundling and per-box revert snapshots (`M2.4`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use deskr_core::{
    BUILTIN_VECTOR_PACK_ID, BoxAppearance, Config, CursorPackManifest, DeskrThemeBundle,
    DesktopDocument, ThemeManifest,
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
    let dst_dir = data_dir.join("cursors").join(&pack_manifest.id);
    fs::create_dir_all(&dst_dir)
        .map_err(|e| PlatformError::OperationFailed(format!("mkdir {}: {e}", dst_dir.display())))?;
    for rel in &bundle.manifest.cursor_pack_files {
        if let Some(sub) = rel.strip_prefix(&prefix)
            && let Some(bytes) = bundle.files.get(rel)
        {
            fs::write(dst_dir.join(sub), bytes).map_err(|e| {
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

pub(crate) fn should_clear_unpacked_theme_wallpaper(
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
