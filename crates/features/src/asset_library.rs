//! Discovery and metadata for the external permissively-licensed `assets/` library (`MIT` & `CC0-1.0`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use deskr_core::{
    BUILTIN_VECTOR_PACK_ID, BoxAppearance, CURSOR_PACK_SCHEMA_VERSION, CursorPackManifest,
    THEME_MANIFEST_SCHEMA_VERSION, ThemeManifest, ThemeMode, WallpaperPosition,
    is_supported_wallpaper_extension, resolve_bundled_assets_dir,
};

/// Metadata for a curated wallpaper in `assets/wallpapers/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperLibraryItem {
    /// Stable filename stem (e.g. `"alpine_day"`).
    pub id: String,
    /// Human-readable title (e.g. `"Alpine Day"`).
    pub title: String,
    /// Absolute path to the wallpaper image on disk.
    pub path: PathBuf,
    /// Verified SPDX license (`"CC0-1.0"`).
    pub license: &'static str,
    /// Optional matched night-mode counterpart path for one-click Day/Night pairing.
    pub night_pair_path: Option<PathBuf>,
}

/// Discovers curated `CC0-1.0` wallpapers in `<assets_dir>/wallpapers/`.
#[must_use]
pub fn discover_wallpaper_library() -> Vec<WallpaperLibraryItem> {
    static CACHED: OnceLock<Vec<WallpaperLibraryItem>> = OnceLock::new();
    CACHED
        .get_or_init(|| {
            let Some(assets) = resolve_bundled_assets_dir() else {
                return Vec::new();
            };
            discover_wallpaper_library_in(&assets.join("wallpapers"))
        })
        .clone()
}

/// Discovers wallpapers in an explicit directory (testable without global env mutation).
#[must_use]
pub fn discover_wallpaper_library_in(wp_dir: &Path) -> Vec<WallpaperLibraryItem> {
    let Ok(entries) = fs::read_dir(wp_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_supported_wallpaper_extension(&p.to_string_lossy()))
        .collect();
    files.sort();
    files
        .iter()
        .map(|p| {
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("wallpaper")
                .to_owned();
            let title = humanize_slug(&stem);
            let night_pair_path = find_night_counterpart(&stem, wp_dir);
            WallpaperLibraryItem {
                id: stem,
                title,
                path: p.clone(),
                license: "CC0-1.0",
                night_pair_path,
            }
        })
        .collect()
}

fn find_night_counterpart(stem: &str, wp_dir: &Path) -> Option<PathBuf> {
    let night_stem = if let Some(prefix) = stem.strip_suffix("_day") {
        format!("{prefix}_night")
    } else if let Some(prefix) = stem.strip_suffix("_dawn") {
        format!("{prefix}_moon")
    } else {
        let prefix = stem.strip_suffix("_light")?;
        format!("{prefix}_dark")
    };
    for ext in ["png", "jpg", "jpeg", "webp"] {
        let cand = wp_dir.join(format!("{night_stem}.{ext}"));
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

fn humanize_slug(slug: &str) -> String {
    slug.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut ch = w.chars();
            match ch.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), ch.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Resolves a cursor pack directory from user `cursors_dir` first, then bundled `assets/cursors/`.
#[must_use]
pub fn resolve_cursor_pack_dir(pack_id: &str, cursors_dir: &Path) -> Option<PathBuf> {
    if pack_id.trim().is_empty()
        || pack_id.contains("..")
        || pack_id.contains('/')
        || pack_id.contains('\\')
    {
        return None;
    }
    let user_dir = cursors_dir.join(pack_id);
    if user_dir.join("pack.toml").is_file() {
        return Some(user_dir);
    }
    if let Some(assets) = resolve_bundled_assets_dir() {
        let bundled = assets.join("cursors").join(pack_id);
        if bundled.join("pack.toml").is_file() {
            return Some(bundled);
        }
    }
    None
}

/// Discovers all available cursor pack manifests (`deskr_vector` + bundled MIT packs + user imports).
#[must_use]
pub fn discover_cursor_pack_manifests(cursors_dir: &Path) -> Vec<CursorPackManifest> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    seen.insert(BUILTIN_VECTOR_PACK_ID.to_owned());
    out.push(CursorPackManifest {
        schema_version: CURSOR_PACK_SCHEMA_VERSION,
        id: BUILTIN_VECTOR_PACK_ID.to_owned(),
        name: "Fluent Vector Adaptive".to_owned(),
        author: "deskr".to_owned(),
        license: "MIT OR Apache-2.0".to_owned(),
        roles: Default::default(),
    });
    for m in read_cursor_manifests_in_dir(cursors_dir) {
        if seen.insert(m.id.clone()) {
            out.push(m);
        }
    }
    for m in bundled_cursor_pack_manifests() {
        if seen.insert(m.id.clone()) {
            out.push(m);
        }
    }
    out
}

fn bundled_cursor_pack_manifests() -> Vec<CursorPackManifest> {
    static BUNDLED: OnceLock<Vec<CursorPackManifest>> = OnceLock::new();
    BUNDLED
        .get_or_init(|| {
            resolve_bundled_assets_dir()
                .map(|a| read_cursor_manifests_in_dir(&a.join("cursors")))
                .unwrap_or_default()
        })
        .clone()
}

fn read_cursor_manifests_in_dir(root: &Path) -> Vec<CursorPackManifest> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut sub: Vec<CursorPackManifest> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let raw = fs::read_to_string(e.path().join("pack.toml")).ok()?;
            CursorPackManifest::parse_and_validate(&raw).ok()
        })
        .collect();
    sub.sort_by(|a, b| a.id.cmp(&b.id));
    sub
}

/// Resolves the on-disk wallpaper file referenced by `manifest.wallpaper_entry`, if available.
#[must_use]
pub fn resolve_theme_wallpaper_path(
    manifest: &ThemeManifest,
    themes_dir: Option<&Path>,
) -> Option<PathBuf> {
    let rel = manifest.wallpaper_entry.as_deref()?;
    if let Some(td) = themes_dir {
        let unpacked = td.join("unpacked").join(&manifest.id).join(rel);
        if unpacked.is_file() {
            return Some(unpacked);
        }
    }
    let assets = resolve_bundled_assets_dir()?;
    let bundled = assets.join(rel);
    bundled.is_file().then_some(bundled)
}

type ThemeSpec = (
    &'static str,
    &'static str,
    ThemeMode,
    u32,
    Option<u32>,
    f32,
    u32,
    &'static str,
    &'static str,
);

const CURATED_THEME_SPECS: [ThemeSpec; 6] = [
    (
        "rose_pine_moon",
        "Rose Pine Moon",
        ThemeMode::Dark,
        0xC4A7E7,
        Some(0x191724),
        0.86,
        0x191724,
        "wallpapers/rose_wave_moon.png",
        "modern_v2_dark",
    ),
    (
        "rose_pine_dawn",
        "Rose Pine Dawn",
        ThemeMode::Light,
        0xD7827E,
        Some(0xFAF4ED),
        0.90,
        0xF2E9E1,
        "wallpapers/rose_wave_dawn.png",
        "modern_v2_light",
    ),
    (
        "nordic_iceberg",
        "Nordic Iceberg",
        ThemeMode::Dark,
        0x38BDF8,
        Some(0x1E293B),
        0.85,
        0x0F172A,
        "wallpapers/iceberg_night.png",
        "aero_modern_dark",
    ),
    (
        "alpine_daylight",
        "Alpine Daylight",
        ThemeMode::Light,
        0x2563EB,
        Some(0xF8FAFC),
        0.88,
        0xE2E8F0,
        "wallpapers/alpine_day.jpg",
        "aero_modern_light",
    ),
    (
        "horizon_dusk",
        "Horizon Dusk",
        ThemeMode::Dark,
        0xF59E0B,
        Some(0x2B2129),
        0.84,
        0x1C1917,
        "wallpapers/tower_horizon.jpg",
        "mini_compact",
    ),
    (
        "monochrome_studio",
        "Monochrome Studio",
        ThemeMode::Dark,
        0x94A3B8,
        Some(0x18181B),
        0.88,
        0x09090B,
        "wallpapers/minimal_geometry.png",
        "modern_inverted",
    ),
];

/// Returns curated full-stack themes pairing `assets/wallpapers/` (`CC0-1.0`) and `assets/cursors/` (`MIT`).
#[must_use]
pub fn curated_library_themes() -> Vec<ThemeManifest> {
    let Some(assets) = resolve_bundled_assets_dir() else {
        return Vec::new();
    };
    if !assets.join("wallpapers").is_dir() || !assets.join("cursors").is_dir() {
        return Vec::new();
    }
    CURATED_THEME_SPECS
        .into_iter()
        .map(|s| lib_theme(s.0, s.1, s.2, s.3, s.4, s.5, s.6, s.7, s.8))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn lib_theme(
    id: &str,
    name: &str,
    theme_mode: ThemeMode,
    accent_rgb: u32,
    box_rgb: Option<u32>,
    opacity: f32,
    bg_rgb: u32,
    wp_rel: &str,
    cursor_pack_id: &str,
) -> ThemeManifest {
    ThemeManifest {
        schema_version: THEME_MANIFEST_SCHEMA_VERSION,
        id: id.to_owned(),
        name: name.to_owned(),
        author: "deskr Curated Library".to_owned(),
        license: "MIT AND CC0-1.0".to_owned(),
        theme_mode,
        use_system_accent: false,
        accent_rgb,
        frosted_glass_enabled: true,
        box_appearance: BoxAppearance {
            opacity,
            away_opacity: 0.45,
            color_rgb: box_rgb,
            ..BoxAppearance::default()
        },
        wallpaper_fit: WallpaperPosition::Fill,
        wallpaper_bg_rgb: bg_rgb,
        wallpaper_entry: Some(wp_rel.to_owned()),
        cursor_enabled: true,
        cursor_pack_id: cursor_pack_id.to_owned(),
        cursor_size_px: 32,
        cursor_pack_files: Vec::new(),
        icon_pack_id: None,
        preview_entry: "preview.svg".to_owned(),
        personalization: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::{CursorRole, validate_cursor_bytes};

    #[test]
    fn bundled_mit_cursor_packs_and_cc0_wallpapers_validate_cleanly() {
        let dir = std::env::temp_dir().join("deskr_empty_user_cursors");
        let packs = discover_cursor_pack_manifests(&dir);
        assert!(
            packs.len() >= 9,
            "expected deskr_vector + 8 MIT packs, got {}",
            packs.len()
        );

        for pack in packs.iter().filter(|p| p.id != BUILTIN_VECTOR_PACK_ID) {
            assert_eq!(pack.license, "MIT");
            let pdir = resolve_cursor_pack_dir(&pack.id, &dir).expect("pack dir");
            assert!(
                pdir.join("LICENSE").is_file(),
                "missing LICENSE in {}",
                pack.id
            );
            for role in CursorRole::ALL {
                let rel = pack.roles.get(role.key_name()).expect("role mapped");
                let raw = fs::read(pdir.join(rel)).expect("read cursor file");
                validate_cursor_bytes(&raw).expect("valid .cur/.ani binary");
            }
        }

        let walls = discover_wallpaper_library();
        assert!(
            walls.len() >= 16,
            "expected >=16 CC0 wallpapers, got {}",
            walls.len()
        );
        assert!(walls.iter().any(|w| w.night_pair_path.is_some()));
        assert_eq!(curated_library_themes().len(), 6);
    }
}
