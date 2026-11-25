//! Core domain identifiers, sorting modes, icon keys, and theme tokens.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
pub use crate::motion::MotionConfig;

/// Unique identifier for a desktop box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BoxId(pub u64);

/// Unique identifier for a tab within a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

/// Unique identifier for an item reference inside a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemId(pub u64);

/// Unique identifier for a workspace snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SnapshotId(pub u64);

/// Stable source key identifying a filesystem or shell item across renames and caching.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum IconSourceKey {
    /// Persistent NTFS/ReFS file identity surviving renames and moves on the same volume.
    FileId {
        /// Volume serial number hosting the file or directory.
        volume_serial: u64,
        /// 128-bit volume-unique file identifier.
        file_id: u128,
    },
    /// Canonical path fallback for virtual shell items, FAT32, or missing paths.
    Path(String),
}

/// Supported item sorting strategies within a tab (`prompt.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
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
    /// Explicitly reversed current item order.
    ReverseOrder,
}

/// Tab sorting configuration combining a [`SortMode`] and sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct TabSort {
    /// Primary sort strategy.
    pub mode: SortMode,
    /// Whether the primary sort order is reversed.
    pub descending: bool,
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
    fn sort_mode_has_all_nine_variants_and_defaults_cleanly() {
        let modes = [
            SortMode::None,
            SortMode::Name,
            SortMode::Size,
            SortMode::ItemType,
            SortMode::DateCreated,
            SortMode::DateModified,
            SortMode::DateAdded,
            SortMode::UsageFrequency,
            SortMode::ReverseOrder,
        ];
        assert_eq!(modes.len(), 9);
        assert_eq!(TabSort::default().mode, SortMode::None);
        assert!(!TabSort::default().descending);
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
