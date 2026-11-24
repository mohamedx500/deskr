#![forbid(unsafe_code)]
//! Versioned extension API and manifest schema for `deskr`.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current semantic version of the extension API contract.
pub const PLUGIN_API_VERSION: &str = "0.1.0";

/// Supported extension categories (`prompt.md` §5.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExtensionKind {
    /// Desktop widget extension.
    Widget,
    /// Wallpaper provider or procedural shader.
    Wallpaper,
    /// Live activity for the Island surface.
    IslandActivity,
    /// Cursor pack bundle.
    CursorPack,
    /// Theme bundle.
    Theme,
    /// Shared data provider.
    DataProvider,
    /// Launcher or hotkey command.
    Command,
}

/// Extension manifest metadata parsed from `manifest.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    /// Reverse-DNS or unique extension identifier.
    pub id: String,
    /// Extension semantic version.
    pub version: String,
    /// Target `PLUGIN_API_VERSION`.
    pub api_version: String,
    /// Extension category.
    pub kind: ExtensionKind,
}

/// Errors raised when validating extension manifests.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PluginApiError {
    /// Manifest field is empty or invalid.
    #[error("invalid manifest field: {0}")]
    InvalidManifest(&'static str),
}

impl ExtensionManifest {
    /// Validates basic required manifest fields.
    pub fn validate(&self) -> Result<(), PluginApiError> {
        if self.id.trim().is_empty() {
            return Err(PluginApiError::InvalidManifest("id must not be empty"));
        }
        if self.version.trim().is_empty() {
            return Err(PluginApiError::InvalidManifest("version must not be empty"));
        }
        if self.api_version.trim().is_empty() {
            return Err(PluginApiError::InvalidManifest(
                "api_version must not be empty",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_validation_checks_required_fields() {
        let valid = ExtensionManifest {
            id: "dev.deskr.sample".to_owned(),
            version: "0.1.0".to_owned(),
            api_version: PLUGIN_API_VERSION.to_owned(),
            kind: ExtensionKind::Widget,
        };
        assert!(valid.validate().is_ok());

        let invalid = ExtensionManifest {
            id: String::new(),
            ..valid
        };
        assert!(matches!(
            invalid.validate(),
            Err(PluginApiError::InvalidManifest(_))
        ));
    }
}
