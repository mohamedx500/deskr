#![forbid(unsafe_code)]
//! Versioned, length-prefixed per-user IPC framing and protocol messages for `deskr`.

pub mod messages;
pub mod messages_response;
pub mod messages_summary;

use std::io::{Read, Write};

use deskr_core::brand;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use messages::{
    BoxDetailsInfo, BoxSummary, ClientMode, DiagnosticsInfo, HostStatusInfo, IpcErrorCode,
    IpcEvent, IpcPayload, IpcRequest, IpcResponse, SnapshotSummary, TabDetailsInfo,
    WallpaperStatusInfo,
};
pub use messages_summary::{
    CursorStatusInfo, PomodoroIpcAction, ThemeStatusInfo, WidgetStatusInfo, XamlStylerStatusInfo,
};

/// Current IPC wire protocol version.
pub const PROTOCOL_VERSION: u32 = 1;
/// Hard ceiling on a single framed IPC payload (`1 MiB`).
pub const MAX_FRAME_BYTES: u32 = 1_048_576;

/// Errors raised during IPC frame encoding, transport I/O, or decoding.
#[derive(Debug, Error)]
pub enum IpcError {
    /// Wire payload failed JSON serialization or deserialization.
    #[error("ipc codec error: {0}")]
    Codec(#[from] serde_json::Error),
    /// Underlying stream I/O failed.
    #[error("ipc i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// Frame protocol version does not match [`PROTOCOL_VERSION`].
    #[error("unsupported protocol version: {0}")]
    VersionMismatch(u32),
    /// Wire frame header was missing, zero-length, or truncated.
    #[error("malformed ipc wire frame: {0}")]
    MalformedFrame(&'static str),
    /// Declared payload length exceeds [`MAX_FRAME_BYTES`].
    #[error("ipc frame length {0} exceeds MAX_FRAME_BYTES ({MAX_FRAME_BYTES})")]
    FrameTooLarge(u32),
}

/// Top-level versioned IPC envelope carrying a request, response, or event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcEnvelope {
    /// Protocol version declared by sender.
    pub version: u32,
    /// Client-assigned correlation identifier (`0` for unsolicited events).
    pub request_id: u64,
    /// Typed IPC message payload.
    pub payload: IpcPayload,
}

impl IpcEnvelope {
    /// Wraps an [`IpcRequest`] in a current-version [`IpcEnvelope`].
    #[must_use]
    pub const fn request(request_id: u64, req: IpcRequest) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            request_id,
            payload: IpcPayload::Request(req),
        }
    }

    /// Wraps an [`IpcResponse`] in a current-version [`IpcEnvelope`].
    #[must_use]
    pub const fn response(request_id: u64, resp: IpcResponse) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            request_id,
            payload: IpcPayload::Response(resp),
        }
    }

    /// Wraps an [`IpcEvent`] in a current-version [`IpcEnvelope`].
    #[must_use]
    pub const fn event(event: IpcEvent) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            request_id: 0,
            payload: IpcPayload::Event(event),
        }
    }
}

/// Returns the versioned per-user pipe endpoint for the given SID.
#[must_use]
pub fn user_pipe_name(sid: &str) -> String {
    brand::pipe_name(sid, PROTOCOL_VERSION)
}

/// Returns the Windows SDDL DACL granting full pipe access strictly to `sid`.
#[must_use]
pub fn user_pipe_sddl(sid: &str) -> String {
    format!("D:(A;;GA;;;{sid})")
}

/// Encodes an [`IpcEnvelope`] into `[len: u32 LE][UTF-8 JSON]`, enforcing [`MAX_FRAME_BYTES`].
pub fn encode_wire_frame(envelope: &IpcEnvelope) -> Result<Vec<u8>, IpcError> {
    if envelope.version != PROTOCOL_VERSION {
        return Err(IpcError::VersionMismatch(envelope.version));
    }
    let json = serde_json::to_vec(envelope)?;
    let len = u32::try_from(json.len()).map_err(|_| IpcError::FrameTooLarge(u32::MAX))?;
    if len == 0 {
        return Err(IpcError::MalformedFrame("empty payload"));
    }
    if len > MAX_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(len));
    }
    let mut frame = Vec::with_capacity(4 + json.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&json);
    Ok(frame)
}

/// Decodes a complete `[len: u32 LE][UTF-8 JSON]` wire buffer and validates protocol version.
pub fn decode_wire_frame(frame: &[u8]) -> Result<IpcEnvelope, IpcError> {
    if frame.len() < 4 {
        return Err(IpcError::MalformedFrame("frame shorter than 4-byte header"));
    }
    let len = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
    validate_frame_len(len)?;
    let payload = &frame[4..];
    if payload.len() != len as usize {
        return Err(IpcError::MalformedFrame(
            "declared length does not match payload bytes",
        ));
    }
    decode_json_payload(payload)
}

/// Writes a length-prefixed [`IpcEnvelope`] frame to `writer`.
pub fn write_frame<W: Write>(writer: &mut W, envelope: &IpcEnvelope) -> Result<(), IpcError> {
    let bytes = encode_wire_frame(envelope)?;
    writer.write_all(&bytes)?;
    writer.flush()?;
    Ok(())
}

/// Reads and validates a single length-prefixed [`IpcEnvelope`] frame from `reader`.
pub fn read_frame<R: Read>(reader: &mut R) -> Result<IpcEnvelope, IpcError> {
    let mut header = [0u8; 4];
    reader.read_exact(&mut header)?;
    let len = u32::from_le_bytes(header);
    validate_frame_len(len)?;
    let mut buf = vec![0u8; len as usize];
    reader.read_exact(&mut buf)?;
    decode_json_payload(&buf)
}

fn validate_frame_len(len: u32) -> Result<(), IpcError> {
    if len == 0 {
        return Err(IpcError::MalformedFrame("zero-length frame"));
    }
    if len > MAX_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(len));
    }
    Ok(())
}

fn decode_json_payload(payload: &[u8]) -> Result<IpcEnvelope, IpcError> {
    let envelope: IpcEnvelope = serde_json::from_slice(payload)?;
    if envelope.version != PROTOCOL_VERSION {
        return Err(IpcError::VersionMismatch(envelope.version));
    }
    Ok(envelope)
}

#[cfg(test)]
#[path = "ipc_tests.rs"]
mod tests;
