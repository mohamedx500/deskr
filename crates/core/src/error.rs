//! Domain error types for `deskr-core`.

use thiserror::Error;

use crate::model::BoxId;

/// Errors raised by pure domain validation and state transitions.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    /// Provided identifier was empty or malformed.
    #[error("invalid identifier: {0}")]
    InvalidIdentifier(String),
    /// Requested entity was not found in the active state.
    #[error("entity not found: {0}")]
    NotFound(String),
    /// Attempted to move or resize a frozen box.
    #[error("box {0:?} is frozen and cannot be moved or resized")]
    BoxFrozen(BoxId),
    /// Schema or domain invariant validation failed.
    #[error("validation failed for '{field}': {reason}")]
    Validation {
        /// Field or invariant name that failed validation.
        field: &'static str,
        /// Human-readable validation failure detail.
        reason: String,
    },
    /// Layout calculation or placement failure.
    #[error("layout error: {0}")]
    Layout(String),
    /// Snapshot creation or restoration failure.
    #[error("snapshot error: {0}")]
    Snapshot(String),
    /// Persisted payload declared an unsupported schema version.
    #[error("unsupported {kind} schema_version {found} (expected {expected})")]
    UnsupportedSchemaVersion {
        /// Logical schema domain (e.g., `"config"`, `"motion"`, `"workspace"`).
        kind: &'static str,
        /// Version discovered in input.
        found: u32,
        /// Version supported by this build.
        expected: u32,
    },
    /// Filesystem I/O failure during persistence.
    #[error("i/o error: {0}")]
    Io(String),
    /// Serialization or schema parsing failure.
    #[error("serialization error: {0}")]
    Serialization(String),
}
