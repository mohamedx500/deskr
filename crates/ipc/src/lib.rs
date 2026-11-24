#![forbid(unsafe_code)]
//! Versioned IPC message framing for `deskr`.

use deskr_core::brand;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current IPC wire protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

/// Errors raised during IPC frame encoding or decoding.
#[derive(Debug, Error)]
pub enum IpcError {
    /// Wire payload failed JSON serialization or deserialization.
    #[error("ipc framing error: {0}")]
    Codec(#[from] serde_json::Error),
    /// Frame protocol version does not match [`PROTOCOL_VERSION`].
    #[error("unsupported protocol version: {0}")]
    VersionMismatch(u32),
}

/// Top-level IPC request and response envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcEnvelope {
    /// Protocol version declared by sender.
    pub version: u32,
    /// Message payload variant.
    pub message: IpcMessage,
}

/// Supported IPC commands across `deskr` process modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpcMessage {
    /// Health probe from `--center` or CLI.
    Ping,
    /// Health acknowledgement from `--host`.
    Pong,
    /// Request immediate restoration of journaled Windows defaults.
    RestoreDefaults,
    /// Request graceful shutdown of `--host`.
    Shutdown,
}

/// Returns the versioned per-user pipe endpoint for the given SID.
#[must_use]
pub fn user_pipe_name(sid: &str) -> String {
    brand::pipe_name(sid, PROTOCOL_VERSION)
}

/// Encodes an [`IpcMessage`] into a versioned JSON frame.
pub fn encode_frame(message: IpcMessage) -> Result<String, IpcError> {
    let envelope = IpcEnvelope {
        version: PROTOCOL_VERSION,
        message,
    };
    Ok(serde_json::to_string(&envelope)?)
}

/// Decodes and version-checks an [`IpcMessage`] frame.
pub fn decode_frame(raw: &str) -> Result<IpcMessage, IpcError> {
    let envelope: IpcEnvelope = serde_json::from_str(raw)?;
    if envelope.version != PROTOCOL_VERSION {
        return Err(IpcError::VersionMismatch(envelope.version));
    }
    Ok(envelope.message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_round_trips_and_rejects_unknown_version() {
        let encoded = encode_frame(IpcMessage::Ping).expect("encode ping");
        assert_eq!(
            decode_frame(&encoded).expect("decode ping"),
            IpcMessage::Ping
        );

        let bad = r#"{"version":99,"message":"Ping"}"#;
        assert!(matches!(
            decode_frame(bad),
            Err(IpcError::VersionMismatch(99))
        ));
    }

    #[test]
    fn user_pipe_uses_protocol_version() {
        assert_eq!(
            user_pipe_name("S-1-5-21-42"),
            r"\\.\pipe\deskr-S-1-5-21-42-v1"
        );
    }
}
