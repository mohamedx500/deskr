#![forbid(unsafe_code)]
//! Pure domain models, branding constants, state journaling, and error types for `deskr`.

pub mod brand;
pub mod error;
pub mod journal;
pub mod model;

pub use error::CoreError;
pub use journal::{
    DesktopIconSnapshot, IconHideMechanism, JournalRecovery, StateJournal, default_journal_path,
};
pub use model::{BoxId, ItemId, MotionConfig, SortMode, TabId, ThemeTokens};
