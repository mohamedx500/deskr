//! Custom cursor roles, configuration, pack manifests, `--worker` job specs, and journal snapshots (`M2.3`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config_reload::val_err;
use crate::error::CoreError;

/// Current cursor pack `pack.toml` schema version.
pub const CURSOR_PACK_SCHEMA_VERSION: u32 = 1;
/// Hard cap on `pack.toml` manifest size (`64 KiB`).
pub const MAX_CURSOR_MANIFEST_BYTES: usize = 64 * 1024;
/// Built-in original vector SVG cursor pack identifier.
pub const BUILTIN_VECTOR_PACK_ID: &str = "deskr_vector";

/// Every standard cursor role exposed by Windows (`HKCU\Control Panel\Cursors`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum CursorRole {
    Arrow,
    Help,
    AppStarting,
    Wait,
    Crosshair,
    IBeam,
    NWPen,
    No,
    SizeNs,
    SizeWe,
    SizeNwse,
    SizeNesw,
    SizeAll,
    UpArrow,
    Hand,
    Pin,
    Person,
}

impl CursorRole {
    /// Exhaustive list of all 17 Windows cursor roles in canonical order.
    pub const ALL: [Self; 17] = [
        Self::Arrow,
        Self::Help,
        Self::AppStarting,
        Self::Wait,
        Self::Crosshair,
        Self::IBeam,
        Self::NWPen,
        Self::No,
        Self::SizeNs,
        Self::SizeWe,
        Self::SizeNwse,
        Self::SizeNesw,
        Self::SizeAll,
        Self::UpArrow,
        Self::Hand,
        Self::Pin,
        Self::Person,
    ];

    /// Exact value name under `HKCU\Control Panel\Cursors`.
    #[must_use]
    pub const fn reg_value_name(self) -> &'static str {
        match self {
            Self::Arrow => "Arrow",
            Self::Help => "Help",
            Self::AppStarting => "AppStarting",
            Self::Wait => "Wait",
            Self::Crosshair => "Crosshair",
            Self::IBeam => "IBeam",
            Self::NWPen => "NWPen",
            Self::No => "No",
            Self::SizeNs => "SizeNS",
            Self::SizeWe => "SizeWE",
            Self::SizeNwse => "SizeNWSE",
            Self::SizeNesw => "SizeNESW",
            Self::SizeAll => "SizeAll",
            Self::UpArrow => "UpArrow",
            Self::Hand => "Hand",
            Self::Pin => "Pin",
            Self::Person => "Person",
        }
    }

    /// Snake-case identifier used in `config.toml` and `pack.toml`.
    #[must_use]
    pub const fn key_name(self) -> &'static str {
        match self {
            Self::Arrow => "arrow",
            Self::Help => "help",
            Self::AppStarting => "app_starting",
            Self::Wait => "wait",
            Self::Crosshair => "crosshair",
            Self::IBeam => "ibeam",
            Self::NWPen => "nw_pen",
            Self::No => "no",
            Self::SizeNs => "size_ns",
            Self::SizeWe => "size_we",
            Self::SizeNwse => "size_nwse",
            Self::SizeNesw => "size_nesw",
            Self::SizeAll => "size_all",
            Self::UpArrow => "up_arrow",
            Self::Hand => "hand",
            Self::Pin => "pin",
            Self::Person => "person",
        }
    }

    /// Resolves a snake-case key or Windows registry value name to [`CursorRole`].
    #[must_use]
    pub fn from_name(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        Self::ALL.into_iter().find(|r| {
            r.key_name().eq_ignore_ascii_case(trimmed)
                || r.reg_value_name().eq_ignore_ascii_case(trimmed)
        })
    }

    /// Win32 `OCR_*` system cursor constant.
    #[must_use]
    pub const fn ocr_id(self) -> u32 {
        match self {
            Self::Arrow => 32512,
            Self::IBeam => 32513,
            Self::Wait => 32514,
            Self::Crosshair => 32515,
            Self::UpArrow => 32516,
            Self::NWPen => 32631,
            Self::SizeNwse => 32642,
            Self::SizeNesw => 32643,
            Self::SizeWe => 32644,
            Self::SizeNs => 32645,
            Self::SizeAll => 32646,
            Self::No => 32648,
            Self::Hand => 32649,
            Self::AppStarting => 32650,
            Self::Help => 32651,
            Self::Pin => 32671,
            Self::Person => 32672,
        }
    }

    /// Default normalized `(x, y)` hotspot in `[0.0, 1.0]` when rasterizing SVG cursors.
    #[must_use]
    pub const fn default_hotspot_norm(self) -> (f32, f32) {
        match self {
            Self::Arrow | Self::Help | Self::AppStarting => (0.125, 0.09375),
            Self::NWPen => (0.125, 0.875),
            Self::UpArrow => (0.5, 0.125),
            Self::Hand => (0.375, 0.125),
            Self::Pin => (0.5, 0.875),
            Self::Wait
            | Self::Crosshair
            | Self::IBeam
            | Self::No
            | Self::SizeNs
            | Self::SizeWe
            | Self::SizeNwse
            | Self::SizeNesw
            | Self::SizeAll
            | Self::Person => (0.5, 0.5),
        }
    }
}

/// Custom cursor settings (`[cursors]` in `config.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorConfig {
    /// Whether `deskr` actively manages custom per-user cursors.
    pub enabled: bool,
    /// Active pack identifier (`"deskr_vector"` or imported pack folder name).
    pub active_pack: String,
    /// Base cursor size at 96 DPI in pixels (`24..=128`, default `32`).
    pub size_px: u16,
    /// Per-role file path overrides keyed by [`CursorRole::key_name`].
    pub per_role_overrides: BTreeMap<String, String>,
    /// Opt-in click-ripple visual feedback (`0` cost/windows/timers when `false`).
    pub click_ripple_enabled: bool,
    /// Opt-in cursor spotlight halo (`0` cost/windows/timers when `false`).
    pub spotlight_enabled: bool,
    /// Opt-in per-application cursor pack overrides keyed by lowercase `.exe` basename (`M2.3`).
    pub per_app_profiles: BTreeMap<String, String>,
}

impl Default for CursorConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            active_pack: BUILTIN_VECTOR_PACK_ID.to_owned(),
            size_px: 32,
            per_role_overrides: BTreeMap::new(),
            click_ripple_enabled: false,
            spotlight_enabled: false,
            per_app_profiles: BTreeMap::new(),
        }
    }
}

impl CursorConfig {
    /// Validates size bounds, pack ID, and per-role override keys.
    pub fn validate(&self) -> Result<(), CoreError> {
        if !(24..=128).contains(&self.size_px) {
            return Err(val_err("cursors.size_px", "must be within 24..=128"));
        }
        if self.active_pack.trim().is_empty()
            || self.active_pack.contains("..")
            || self.active_pack.contains('/')
            || self.active_pack.contains('\\')
        {
            return Err(val_err(
                "cursors.active_pack",
                "must be a simple pack identifier",
            ));
        }
        if self.per_role_overrides.len() > CursorRole::ALL.len() {
            return Err(val_err("cursors.per_role_overrides", "too many entries"));
        }
        for (role_key, path) in &self.per_role_overrides {
            if CursorRole::from_name(role_key).is_none() {
                return Err(val_err(
                    "cursors.per_role_overrides",
                    "unknown cursor role key",
                ));
            }
            if path.trim().is_empty() {
                return Err(val_err(
                    "cursors.per_role_overrides",
                    "override path must not be empty",
                ));
            }
        }
        crate::cursor_profiles::validate_per_app_profiles(&self.per_app_profiles)?;
        Ok(())
    }

    /// Standard multi-DPI pixel sizes (`100%`, `125%`, `150%`, `200%`) derived from `size_px`.
    #[must_use]
    pub fn dpi_raster_sizes(&self) -> [u16; 4] {
        let b = u32::from(self.size_px.clamp(24, 128));
        [
            b.min(256) as u16,
            ((b * 5) / 4).min(256) as u16,
            ((b * 3) / 2).min(256) as u16,
            (b * 2).min(256) as u16,
        ]
    }
}

/// Captured pre-modification `HKCU\Control Panel\Cursors` scheme for multi-path restoration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CursorSnapshot {
    /// Original default `(Default)` scheme name under `HKCU\Control Panel\Cursors`.
    pub scheme_name: Option<String>,
    /// Original `Scheme Source` DWORD value, if present.
    pub scheme_source: Option<u32>,
    /// Original `CursorBaseSize` DWORD value, if present.
    pub cursor_base_size: Option<u32>,
    /// Original string value for each of the 17 [`CursorRole::reg_value_name`] entries.
    pub role_paths: BTreeMap<String, Option<String>>,
    /// Whether `deskr` actively mutated the user's cursor scheme during this session.
    pub modified_by_deskr: bool,
}

/// Portable cursor pack manifest (`pack.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorPackManifest {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Stable pack slug (`[a-zA-Z0-9_-]+`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Author attribution.
    pub author: String,
    /// SPDX license expression.
    pub license: String,
    /// Relative filenames (`*.cur`, `*.ani`, or `*.svg`) keyed by [`CursorRole::key_name`].
    pub roles: BTreeMap<String, String>,
}

impl CursorPackManifest {
    /// Parses and validates a `pack.toml` string (`<= 64 KiB`).
    pub fn parse_and_validate(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > MAX_CURSOR_MANIFEST_BYTES {
            return Err(val_err("cursor_pack", "pack.toml exceeds 64 KiB"));
        }
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let manifest: Self = toml::from_str(clean)
            .map_err(|e| CoreError::Serialization(format!("invalid pack.toml: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validates pack metadata and safe relative asset filenames.
    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != CURSOR_PACK_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedSchemaVersion {
                kind: "cursor_pack",
                found: self.schema_version,
                expected: CURSOR_PACK_SCHEMA_VERSION,
            });
        }
        if self.id.trim().is_empty()
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(val_err("cursor_pack.id", "invalid pack id"));
        }
        if self.name.trim().is_empty() || self.roles.is_empty() {
            return Err(val_err("cursor_pack", "name and roles must be non-empty"));
        }
        for (role_k, rel_file) in &self.roles {
            if CursorRole::from_name(role_k).is_none() {
                return Err(val_err("cursor_pack.roles", "unknown cursor role"));
            }
            if rel_file.trim().is_empty()
                || rel_file.contains("..")
                || rel_file.contains('/')
                || rel_file.contains('\\')
                || rel_file.contains(':')
            {
                return Err(val_err(
                    "cursor_pack.roles",
                    "asset must be a safe relative file name",
                ));
            }
        }
        Ok(())
    }

    /// Serializes this manifest to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        self.validate()?;
        toml::to_string_pretty(self)
            .map_err(|e| CoreError::Serialization(format!("pack.toml encode: {e}")))
    }
}

/// Single SVG-to-`.cur` rasterization target inside [`CursorRasterJobSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorRasterEntry {
    /// Input `.svg` file on disk.
    pub svg_path: PathBuf,
    /// Output `.cur` file written atomically.
    pub out_cur_path: PathBuf,
    /// Default normalized `(x, y)` hotspot fallback when SVG omits `data-hotspot-*`.
    pub hotspot_norm: (f32, f32),
}

/// Serializable `--worker --job cursor-svg:<manifest_json_path>` batch job specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CursorRasterJobSpec {
    /// Target pixel edge sizes (e.g. `[32, 40, 48, 64]`) baked into each output `.cur`.
    pub sizes_px: Vec<u16>,
    /// SVG entries to rasterize in this short-lived worker invocation.
    pub entries: Vec<CursorRasterEntry>,
}

impl CursorRasterJobSpec {
    /// Serializes this job specification to JSON.
    pub fn to_json_string(&self) -> Result<String, CoreError> {
        serde_json::to_string(self)
            .map_err(|e| CoreError::Serialization(format!("cursor job encode: {e}")))
    }

    /// Parses and validates a JSON manifest string into [`CursorRasterJobSpec`].
    pub fn from_json_str(raw: &str) -> Result<Self, CoreError> {
        if raw.len() > 256 * 1024 {
            return Err(val_err("cursor_job", "manifest exceeds 256 KiB"));
        }
        let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(raw);
        let spec: Self = serde_json::from_str(clean)
            .map_err(|e| CoreError::Serialization(format!("cursor job decode: {e}")))?;
        if spec.sizes_px.is_empty()
            || spec.sizes_px.len() > 8
            || spec.sizes_px.iter().any(|&s| !(16..=256).contains(&s))
            || spec.entries.is_empty()
            || spec.entries.len() > 64
        {
            return Err(val_err("cursor_job", "invalid sizes_px or entries count"));
        }
        Ok(spec)
    }
}

#[cfg(test)]
#[path = "cursors_tests.rs"]
mod tests;
