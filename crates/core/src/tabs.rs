//! Tab sources, view modes, icon sizing, and tab domain models.

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::items::ItemKind;
use crate::model::{ItemId, TabId, TabSort};

/// Semantic item category evaluated against [`ItemKind`] and normalized extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemCategory {
    /// Regular filesystem file (`ItemKind::File`).
    File,
    /// Directory (`ItemKind::Directory`).
    Folder,
    /// Shortcut (`ItemKind::Shortcut` or `.lnk` / `.url`).
    Shortcut,
    /// Executable (`ItemKind::Application` or `.exe` / `.msi` / `.bat` / `.cmd` / `.ps1` / `.com` / `.scr`).
    Executable,
    /// Document formats (`.pdf`, `.doc`, `.docx`, `.txt`, `.md`, `.rtf`, `.odt`, `.xls`, `.xlsx`, `.csv`, `.ppt`, `.pptx`).
    Document,
    /// Image formats (`.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`, `.bmp`, `.ico`, `.svg`, `.tif`, `.tiff`, `.heic`, `.avif`).
    Image,
    /// Video formats (`.mp4`, `.mkv`, `.mov`, `.avi`, `.wmv`, `.webm`, `.m4v`, `.flv`, `.mpg`, `.mpeg`).
    Video,
    /// Audio formats (`.mp3`, `.wav`, `.flac`, `.aac`, `.ogg`, `.m4a`, `.wma`, `.opus`).
    Audio,
    /// Archive formats (`.zip`, `.7z`, `.rar`, `.tar`, `.gz`, `.bz2`, `.xz`, `.zst`, `.cab`, `.iso`).
    Archive,
}

/// Timestamp field inspected by [`RuleExpr::Date`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DateField {
    /// `ItemMetadata::created_epoch_secs`.
    Created,
    /// `ItemMetadata::modified_epoch_secs`.
    Modified,
    /// `ItemMetadata::added_epoch_secs`.
    Added,
}

/// Date comparison predicate evaluated relative to [`crate::rules::RuleEvalContext::now_epoch_secs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DatePredicate {
    /// Strictly before `epoch_secs` (ignoring unset `0` timestamps).
    BeforeEpochSecs(u64),
    /// Strictly after `epoch_secs` (ignoring unset `0` timestamps).
    AfterEpochSecs(u64),
    /// Within the last `days` (`days * 86_400` seconds) of `now_epoch_secs`.
    WithinLastDays(u32),
    /// Within the last `secs` seconds of `now_epoch_secs`.
    WithinLastSecs(u64),
}

/// Declarative rule predicate used by rule-based tabs and inbox routing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RuleExpr {
    /// Matches items whose normalized extension equals the value (case-insensitive, optional leading dot).
    Extension(String),
    /// Matches items whose normalized extension equals any value in the list (case-insensitive, optional leading dot).
    Extensions(Vec<String>),
    /// Matches items of the given coarse [`ItemKind`].
    ItemKind(ItemKind),
    /// Matches items of the given semantic [`ItemCategory`].
    Category(ItemCategory),
    /// Matches item display names against a case-insensitive glob pattern (`*` / `?`).
    NameGlob(String),
    /// Matches files at least `u64` bytes in size.
    SizeAtLeast(u64),
    /// Matches files at most `u64` bytes in size.
    SizeAtMost(u64),
    /// Matches a date predicate against `Created`, `Modified`, or `Added`.
    Date {
        /// Timestamp field to inspect.
        field: DateField,
        /// Date comparison predicate.
        predicate: DatePredicate,
    },
    /// Matches items modified within the given number of seconds.
    ModifiedWithinSecs(u64),
    /// Logical conjunction of nested predicates (empty `All` evaluates to `true`).
    #[serde(alias = "And")]
    All(Vec<RuleExpr>),
    /// Logical disjunction of nested predicates (empty `Any` evaluates to `false`).
    #[serde(alias = "Or")]
    Any(Vec<RuleExpr>),
    /// Logical negation of a nested predicate.
    Not(Box<RuleExpr>),
}

/// Origin strategy populating a [`DesktopTab`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TabSource {
    /// User-curated manual list of item references.
    #[default]
    Manual,
    /// Live folder portal backed by filesystem watching.
    FolderPortal {
        /// Target folder path mirrored by the portal.
        root_path: String,
        /// Whether subdirectories are included.
        recursive: bool,
        /// Optional inclusion glob filters.
        include_globs: Vec<String>,
        /// Optional exclusion glob filters.
        exclude_globs: Vec<String>,
    },
    /// Rule-based dynamic collection matching desktop/inbox items.
    RuleBased {
        /// Predicate expressions applied to candidate items.
        rules: Vec<RuleExpr>,
        /// `true` requires all predicates (`AND`); `false` matches any (`OR`).
        match_all: bool,
    },
}

/// Visual layout mode for items inside a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum BoxViewKind {
    /// Multi-column icon grid.
    #[default]
    Grid,
    /// Single-column compact list.
    List,
}

/// Logical icon edge size presets and validated custom DIP sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum IconSize {
    /// Small icons (`32` DIP).
    Small,
    /// Medium icons (`48` DIP, default).
    #[default]
    Medium,
    /// Large icons (`64` DIP).
    Large,
    /// Custom icon edge size clamped to `16..=128` DIP.
    Custom(u16),
}

impl IconSize {
    /// Minimum allowed custom icon size in DIPs.
    pub const MIN_DIP: u16 = 16;
    /// Maximum allowed custom icon size in DIPs.
    pub const MAX_DIP: u16 = 128;

    /// Returns the logical icon edge size in DIPs.
    #[must_use]
    pub const fn dip(self) -> u16 {
        match self {
            Self::Small => 32,
            Self::Medium => 48,
            Self::Large => 64,
            Self::Custom(px) => {
                if px < Self::MIN_DIP {
                    Self::MIN_DIP
                } else if px > Self::MAX_DIP {
                    Self::MAX_DIP
                } else {
                    px
                }
            }
        }
    }

    /// Validates that a custom icon size falls inside `16..=128` DIP.
    pub fn validate(self) -> Result<(), CoreError> {
        if let Self::Custom(px) = self
            && !(Self::MIN_DIP..=Self::MAX_DIP).contains(&px)
        {
            return Err(CoreError::Validation {
                field: "icon_size",
                reason: format!("custom icon size {px} outside 16..=128 DIP"),
            });
        }
        Ok(())
    }
}

/// Per-tab presentation settings (`prompt.md` §5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewMode {
    /// Grid or list layout.
    pub kind: BoxViewKind,
    /// Logical icon edge size.
    pub icon_size: IconSize,
    /// Whether item names are shown beneath/beside icons.
    pub show_names: bool,
}

impl Default for ViewMode {
    fn default() -> Self {
        Self {
            kind: BoxViewKind::Grid,
            icon_size: IconSize::Medium,
            show_names: true,
        }
    }
}

/// Tab belonging to a [`DesktopBox`](crate::snapshot::DesktopBox).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DesktopTab {
    /// Unique identifier for this tab.
    pub id: TabId,
    /// Human-readable tab title.
    pub name: String,
    /// Tab population source (manual, folder portal, or rule-based).
    pub source: TabSource,
    /// Sort mode and direction for this tab.
    pub sort: TabSort,
    /// Visual view mode for this tab.
    pub view: ViewMode,
    /// Ordered item IDs displayed in this tab (referring into `WorkspaceState.items`).
    pub item_ids: Vec<ItemId>,
}

#[cfg(test)]
#[path = "tabs_tests.rs"]
mod tests;
