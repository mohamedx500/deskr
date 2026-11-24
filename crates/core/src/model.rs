//! Core domain identifiers, sorting modes, and configuration tokens.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Unique identifier for a desktop box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BoxId(pub u64);

/// Unique identifier for a tab within a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// Unique identifier for an item reference inside a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ItemId(pub u64);

/// Supported item sorting strategies within a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SortMode {
    /// Manual ordering preserved by the user.
    #[default]
    None,
    /// Alphabetical by display name.
    Name,
    /// File byte size.
    Size,
    /// File or shell item type.
    ItemType,
    /// Creation timestamp.
    DateCreated,
    /// Last modification timestamp.
    DateModified,
    /// Timestamp when added to the box tab.
    DateAdded,
    /// Observed launch or activation frequency.
    UsageFrequency,
}

/// Core semantic theme token baseline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeTokens {
    /// Whether the theme expects right-to-left layout mirroring.
    pub rtl: bool,
    /// Accent color encoded as `0xRRGGBB`.
    pub accent_rgb: u32,
}

impl Default for ThemeTokens {
    fn default() -> Self {
        Self {
            rtl: false,
            accent_rgb: 0x0078D4,
        }
    }
}

/// Motion duration and spring configuration loaded from `motion.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionConfig {
    /// Short UI transition duration in milliseconds.
    pub transition_ms: u16,
    /// Respect OS "reduce animations" setting.
    pub respect_reduce_motion: bool,
}

impl Default for MotionConfig {
    fn default() -> Self {
        Self {
            transition_ms: 180,
            respect_reduce_motion: true,
        }
    }
}

/// Validates a non-empty, whitespace-trimmed domain name.
pub fn validate_non_empty_name(raw: &str) -> Result<String, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidIdentifier(
            "name must not be empty".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_name_rejects_whitespace() {
        assert!(matches!(
            validate_non_empty_name("   "),
            Err(CoreError::InvalidIdentifier(_))
        ));
        assert_eq!(
            validate_non_empty_name("  Coding  "),
            Ok("Coding".to_owned())
        );
    }

    #[test]
    fn default_theme_tokens_and_motion_are_valid() {
        let theme = ThemeTokens::default();
        assert!(!theme.rtl);
        let motion = MotionConfig::default();
        assert!(motion.transition_ms <= 400);
        assert!(motion.respect_reduce_motion);
    }
}
