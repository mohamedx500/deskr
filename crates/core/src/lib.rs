#![forbid(unsafe_code)]
//! Pure domain models, branding constants, and error types for `deskr`.

pub mod brand;
pub mod error;
pub mod model;

pub use error::CoreError;
pub use model::{BoxId, ItemId, MotionConfig, SortMode, TabId, ThemeTokens};
