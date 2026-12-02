//! `.deskrtheme` bundle manifests, built-in themes, user-mode personalization, and journal snapshots (`M2.4`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::appearance::{BoxAppearance, MAX_RGB_U32};
use crate::asset_security::inspect_image_header;
use crate::config::ThemeMode;
use crate::config_reload::val_err;
use crate::cursor_format::{MAX_CURSOR_FILE_BYTES, validate_cursor_bytes};
use crate::cursors::BUILTIN_VECTOR_PACK_ID;
use crate::error::CoreError;
pub use crate::personalization::{
    DesktopIconStyleConfig, DesktopIconStylePreset, PersonalizationConfig, PersonalizationSnapshot,
    StartMenuStylePreset, TaskbarAlignment, TaskbarStylePreset,
};
use crate::preblur::WallpaperPosition;
use crate::zip_store::{read_stored_zip, validate_archive_entry_path, write_stored_zip};

/// Current `manifest.toml` schema version inside `.deskrtheme` bundles.
pub const THEME_MANIFEST_SCHEMA_VERSION: u32 = 1;
/// Canonical file extension for exported theme bundles.
pub const DESKRTHEME_EXTENSION: &str = "deskrtheme";

/// `[themes]` section inside `config.toml` (`M2.4`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ThemeConfig {
    /// Active theme identifier (`None` when customized manually).
    pub active_theme_id: Option<String>,
    /// User-mode taskbar and desktop icon personalization settings.
    pub personalization: PersonalizationConfig,
}

impl ThemeConfig {
    /// Validates theme ID and personalization bounds.
    pub fn validate(&self) -> Result<(), CoreError> {
        if let Some(ref id) = self.active_theme_id
            && (id.trim().is_empty() || id.contains("..") || id.contains('/') || id.contains('\\'))
        {
            return Err(val_err("themes.active_theme_id", "invalid theme id"));
        }
        self.personalization.validate()
    }
}

/// `manifest.toml` inside a `.deskrtheme` ZIP bundle (`prompt.md` §5.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeManifest {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Stable ASCII theme slug (`[a-zA-Z0-9_-]+`).
    pub id: String,
    /// Human-readable theme name.
    pub name: String,
    /// Author attribution.
    pub author: String,
    /// SPDX license expression.
    pub license: String,
    /// Color palette mode.
    pub theme_mode: ThemeMode,
    /// Whether to follow OS system accent color.
    pub use_system_accent: bool,
    /// Custom accent color (`0xRRGGBB`).
    pub accent_rgb: u32,
    /// Enable frosted glass backdrop behind boxes.
    pub frosted_glass_enabled: bool,
    /// Default box appearance applied to boxes.
    pub box_appearance: BoxAppearance,
    /// Wallpaper fit mode.
    pub wallpaper_fit: WallpaperPosition,
    /// Solid wallpaper background color (`0xRRGGBB`).
    pub wallpaper_bg_rgb: u32,
    /// Optional bundled wallpaper image path inside the zip (`"wallpaper/..."`).
    pub wallpaper_entry: Option<String>,
    /// Whether this theme activates custom cursors.
    pub cursor_enabled: bool,
    /// Cursor pack identifier (`"deskr_vector"` or bundled pack).
    pub cursor_pack_id: String,
    /// Base cursor size in pixels (`24..=128`).
    pub cursor_size_px: u16,
    /// Optional bundled custom cursor pack files inside the zip (`"cursors/<pack>/..."`).
    #[serde(default)]
    pub cursor_pack_files: Vec<String>,
    /// Optional icon pack slug (`None` uses Windows OS shell icons via `IShellItemImageFactory`).
    #[serde(default)]
    pub icon_pack_id: Option<String>,
    /// Bundled preview asset path inside the zip (e.g. `"preview.svg"`).
    pub preview_entry: String,
    /// Optional user-mode personalization settings bundled with the theme.
    #[serde(default)]
    pub personalization: Option<PersonalizationConfig>,
}

impl ThemeManifest {
    /// Parses and validates `manifest.toml` text (`<= 64 KiB`).
    pub fn parse_and_validate(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > 64 * 1024 {
            return Err(val_err("theme_manifest", "manifest.toml exceeds 64 KiB"));
        }
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let parsed: Self = toml::from_str(clean)
            .map_err(|e| CoreError::Serialization(format!("invalid theme manifest: {e}")))?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Validates all fields and relative archive paths.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != THEME_MANIFEST_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "theme_manifest",
                found: self.schema_version,
                expected: THEME_MANIFEST_SCHEMA_VERSION,
            });
        }
        if self.id.trim().is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            || self.name.trim().is_empty()
        {
            return Err(val_err("theme_manifest", "invalid id or empty name"));
        }
        if self.accent_rgb > MAX_RGB_U32
            || self.wallpaper_bg_rgb > MAX_RGB_U32
            || !(24..=128).contains(&self.cursor_size_px)
        {
            return Err(val_err(
                "theme_manifest",
                "color or cursor size out of range",
            ));
        }
        self.box_appearance.validate()?;
        validate_archive_entry_path(&self.preview_entry)?;
        if let Some(ref wp) = self.wallpaper_entry {
            validate_archive_entry_path(wp)?;
        }
        for cp in &self.cursor_pack_files {
            validate_archive_entry_path(cp)?;
        }
        if let Some(ref ip) = self.icon_pack_id
            && (ip.trim().is_empty()
                || !ip
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
        {
            return Err(val_err("theme_manifest", "invalid icon_pack_id"));
        }
        if let Some(ref p) = self.personalization {
            p.validate()?;
        }
        Ok(())
    }

    /// Serializes this manifest to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        self.validate()?;
        toml::to_string_pretty(self)
            .map_err(|e| CoreError::Serialization(format!("theme manifest encode: {e}")))
    }
}

/// Complete `.deskrtheme` bundle in memory (`manifest.toml` + `preview` + optional assets).
#[derive(Debug, Clone, PartialEq)]
pub struct DeskrThemeBundle {
    /// Validated `manifest.toml`.
    pub manifest: ThemeManifest,
    /// Additional archive files keyed by relative path (always includes `manifest.preview_entry`).
    pub files: BTreeMap<String, Vec<u8>>,
}

impl DeskrThemeBundle {
    /// Packs `manifest.toml` and `files` into a validated `.deskrtheme` PKZIP byte vector.
    pub fn to_zip_bytes(&self) -> Result<Vec<u8>, CoreError> {
        self.manifest.validate()?;
        if !self.files.contains_key(&self.manifest.preview_entry) {
            return Err(val_err("deskrtheme", "missing declared preview_entry file"));
        }
        if let Some(ref wp) = self.manifest.wallpaper_entry
            && !self.files.contains_key(wp)
        {
            return Err(val_err(
                "deskrtheme",
                "missing declared wallpaper_entry file",
            ));
        }
        for cp in &self.manifest.cursor_pack_files {
            if !self.files.contains_key(cp) {
                return Err(val_err("deskrtheme", "missing declared cursor pack file"));
            }
        }
        let mut all = self.files.clone();
        all.insert(
            "manifest.toml".to_owned(),
            self.manifest.to_toml_string()?.into_bytes(),
        );
        write_stored_zip(&all)
    }

    /// Unpacks and validates a `.deskrtheme` PKZIP byte slice.
    pub fn from_zip_bytes(raw: &[u8]) -> Result<Self, CoreError> {
        let mut entries = read_stored_zip(raw)?;
        let manifest_bytes = entries
            .remove("manifest.toml")
            .ok_or_else(|| val_err("deskrtheme", "archive missing manifest.toml"))?;
        let manifest_str = std::str::from_utf8(&manifest_bytes)
            .map_err(|_| val_err("deskrtheme", "manifest.toml is not UTF-8"))?;
        let manifest = ThemeManifest::parse_and_validate(manifest_str)?;
        if !entries.contains_key(&manifest.preview_entry) {
            return Err(val_err("deskrtheme", "archive missing preview_entry asset"));
        }
        if let Some(ref wp) = manifest.wallpaper_entry
            && !entries.contains_key(wp)
        {
            return Err(val_err(
                "deskrtheme",
                "archive missing wallpaper_entry asset",
            ));
        }
        for cp in &manifest.cursor_pack_files {
            if !entries.contains_key(cp) {
                return Err(val_err("deskrtheme", "archive missing cursor pack asset"));
            }
        }
        validate_bundle_payloads(&manifest, &entries)?;
        Ok(Self {
            manifest,
            files: entries,
        })
    }
}

fn validate_bundle_payloads(
    manifest: &ThemeManifest,
    entries: &BTreeMap<String, Vec<u8>>,
) -> Result<(), CoreError> {
    if !manifest
        .preview_entry
        .to_ascii_lowercase()
        .ends_with(".svg")
        && let Some(bytes) = entries.get(&manifest.preview_entry)
    {
        inspect_image_header(bytes)?;
    }
    if let Some(ref wp) = manifest.wallpaper_entry
        && let Some(bytes) = entries.get(wp)
    {
        inspect_image_header(bytes)?;
    }
    for cp in &manifest.cursor_pack_files {
        let lower = cp.to_ascii_lowercase();
        if (lower.ends_with(".cur") || lower.ends_with(".ani"))
            && let Some(bytes) = entries.get(cp)
        {
            if bytes.len() > MAX_CURSOR_FILE_BYTES {
                return Err(val_err("deskrtheme", "bundled cursor exceeds 4 MiB"));
            }
            validate_cursor_bytes(bytes)?;
        }
    }
    Ok(())
}

/// Panic-free fuzz entrypoint for `.deskrtheme` ZIP + `manifest.toml` parsing (`M2.4`).
pub fn fuzz_parse_deskrtheme(raw: &[u8]) {
    let _ = DeskrThemeBundle::from_zip_bytes(raw);
    if raw.len() <= 64 * 1024
        && let Ok(s) = std::str::from_utf8(raw)
    {
        let _ = ThemeManifest::parse_and_validate(s);
    }
}

/// Returns the 3 original built-in v1.0 theme presets (`fluent_calm`, `slate_dark`, `paper_light`).
#[must_use]
pub fn builtin_theme_manifests() -> [ThemeManifest; 3] {
    [
        make_builtin(
            "fluent_calm",
            "Fluent Calm",
            ThemeMode::System,
            true,
            0x0078D4,
            0.82,
            false,
        ),
        make_builtin(
            "slate_dark",
            "Slate Dark",
            ThemeMode::Dark,
            false,
            0x38BDF8,
            0.86,
            true,
        ),
        make_builtin(
            "paper_light",
            "Paper Light",
            ThemeMode::Light,
            false,
            0x0F766E,
            0.94,
            false,
        ),
    ]
}

fn make_builtin(
    id: &str,
    name: &str,
    theme_mode: ThemeMode,
    use_system_accent: bool,
    accent_rgb: u32,
    opacity: f32,
    cursor_enabled: bool,
) -> ThemeManifest {
    ThemeManifest {
        schema_version: THEME_MANIFEST_SCHEMA_VERSION,
        id: id.to_owned(),
        name: name.to_owned(),
        author: "deskr".to_owned(),
        license: "MIT OR Apache-2.0".to_owned(),
        theme_mode,
        use_system_accent,
        accent_rgb,
        frosted_glass_enabled: true,
        box_appearance: BoxAppearance {
            opacity,
            away_opacity: 0.45,
            ..BoxAppearance::default()
        },
        wallpaper_fit: WallpaperPosition::Fill,
        wallpaper_bg_rgb: if theme_mode == ThemeMode::Light {
            0xE2E8F0
        } else {
            0x0F172A
        },
        wallpaper_entry: None,
        cursor_enabled,
        cursor_pack_id: BUILTIN_VECTOR_PACK_ID.to_owned(),
        cursor_size_px: 32,
        cursor_pack_files: Vec::new(),
        icon_pack_id: None,
        preview_entry: "preview.svg".to_owned(),
        personalization: None,
    }
}

/// Generates a compact deterministic SVG preview card embedded in exported `.deskrtheme` bundles.
#[must_use]
pub fn generate_theme_preview_svg(manifest: &ThemeManifest) -> Vec<u8> {
    let bg = format!("#{:06X}", manifest.wallpaper_bg_rgb & 0x00FF_FFFF);
    let acc = format!("#{:06X}", manifest.accent_rgb & 0x00FF_FFFF);
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180"><rect width="320" height="180" fill="{bg}"/><rect x="24" y="24" width="160" height="112" rx="12" fill="#1E293B" stroke="{acc}" stroke-width="2"/><circle cx="268" cy="52" r="16" fill="{acc}"/></svg>"##
    )
    .into_bytes()
}

#[cfg(test)]
#[path = "themes_tests.rs"]
mod tests;
