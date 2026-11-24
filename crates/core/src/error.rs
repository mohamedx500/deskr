//! Domain error types for `deskr-core`.

use thiserror::Error;

/// Errors raised by pure domain validation and state transitions.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoreError {
    /// Provided identifier was empty or malformed.
    #[error("invalid identifier: {0}")]
    InvalidIdentifier(String),
    /// Requested entity was not found in the active state.
    #[error("entity not found: {0}")]
    NotFound(String),
    /// Filesystem I/O failure during persistence.
    #[error("i/o error: {0}")]
    Io(String),
    /// Serialization or schema parsing failure.
    #[error("serialization error: {0}")]
    Serialization(String),
}
