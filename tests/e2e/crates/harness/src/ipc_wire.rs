//! Length-prefixed JSON wire-frame codec for `deskr` IPC pipes (`v1`).

use std::fs::File;
use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::types::HarnessError;

/// Current `deskr` IPC wire protocol version.
pub const PROTOCOL_VERSION: u32 = 1;
/// Hard ceiling on a single framed IPC payload (`1 MiB`).
pub const MAX_FRAME_BYTES: u32 = 1_048_576;

/// Opaque-box versioned IPC envelope mirroring `deskr_ipc::IpcEnvelope`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveEnvelope {
    /// Protocol version (`1`).
    pub version: u32,
    /// Client-assigned correlation identifier (`0` for events).
    pub request_id: u64,
    /// JSON payload (`{"Request": ...}`, `{"Response": ...}`, or `{"Event": ...}`).
    pub payload: Value,
}

impl LiveEnvelope {
    /// Builds a `v1` request envelope wrapping `req_json` inside `{"Request": req_json}`.
    #[must_use]
    pub fn request(request_id: u64, req_json: Value) -> Self {
        Self {
            version: PROTOCOL_VERSION,
            request_id,
            payload: serde_json::json!({ "Request": req_json }),
        }
    }
}

/// Encodes `envelope` as `[len: u32 LE][UTF-8 JSON]` and writes it to `pipe`.
pub fn write_envelope(pipe: &mut File, envelope: &LiveEnvelope) -> Result<(), HarnessError> {
    let json = serde_json::to_vec(envelope)
        .map_err(|e| HarnessError::Probe(format!("serialize IPC envelope: {e}")))?;
    let len = u32::try_from(json.len())
        .map_err(|_| HarnessError::Probe("IPC frame exceeds u32".to_owned()))?;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(HarnessError::Probe(format!("invalid IPC length {len}")));
    }
    let mut frame = Vec::with_capacity(4 + json.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&json);
    write_raw_bytes(pipe, &frame)
}

/// Writes raw unvalidated bytes directly to `pipe` (used for adversarial framing tests).
pub fn write_raw_bytes(pipe: &mut File, raw: &[u8]) -> Result<(), HarnessError> {
    pipe.write_all(raw)
        .and_then(|()| pipe.flush())
        .map_err(|e| HarnessError::Probe(format!("write IPC bytes: {e}")))
}

/// Reads and validates a single `[len: u32 LE][UTF-8 JSON]` frame from `pipe`.
pub fn read_envelope<R: Read>(pipe: &mut R) -> Result<LiveEnvelope, HarnessError> {
    let mut hdr = [0u8; 4];
    pipe.read_exact(&mut hdr)
        .map_err(|e| HarnessError::Probe(format!("read IPC header: {e}")))?;
    let len = u32::from_le_bytes(hdr);
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(HarnessError::Probe(format!("invalid IPC frame len {len}")));
    }
    let mut buf = vec![0u8; len as usize];
    pipe.read_exact(&mut buf)
        .map_err(|e| HarnessError::Probe(format!("read IPC body: {e}")))?;
    let env: LiveEnvelope = serde_json::from_slice(&buf)
        .map_err(|e| HarnessError::Probe(format!("decode IPC JSON: {e}")))?;
    if env.version != PROTOCOL_VERSION {
        return Err(HarnessError::Probe(format!(
            "unsupported IPC protocol version {} (expected {PROTOCOL_VERSION})",
            env.version
        )));
    }
    Ok(env)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn read_envelope_accepts_v1_and_rejects_bad_version() {
        let ok = LiveEnvelope {
            version: PROTOCOL_VERSION,
            request_id: 3,
            payload: serde_json::json!({ "Response": "Pong" }),
        };
        let bytes = serde_json::to_vec(&ok).unwrap_or_default();
        let mut framed = (bytes.len() as u32).to_le_bytes().to_vec();
        framed.extend_from_slice(&bytes);
        let decoded = read_envelope(&mut Cursor::new(framed));
        assert_eq!(decoded.ok(), Some(ok));

        let bad = LiveEnvelope {
            version: 77,
            request_id: 3,
            payload: serde_json::json!({ "Response": "Pong" }),
        };
        let bad_bytes = serde_json::to_vec(&bad).unwrap_or_default();
        let mut bad_framed = (bad_bytes.len() as u32).to_le_bytes().to_vec();
        bad_framed.extend_from_slice(&bad_bytes);
        assert!(read_envelope(&mut Cursor::new(bad_framed)).is_err());
    }
}
