//! Length-prefixed JSON wire-frame reader and writer for `deskr` IPC pipes.

use std::fs::File;
use std::io::{Read, Write};

use deskr_e2e_harness::HarnessError;

use crate::ipc_types::{IpcEnvelope, MAX_FRAME_BYTES, PROTOCOL_VERSION};

pub(crate) fn write_ipc_frame(pipe: &mut File, envelope: &IpcEnvelope) -> Result<(), HarnessError> {
    let json = serde_json::to_vec(envelope)
        .map_err(|e| HarnessError::Probe(format!("serialize IPC frame: {e}")))?;
    let len = u32::try_from(json.len())
        .map_err(|_| HarnessError::Probe("IPC frame exceeds u32".to_owned()))?;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(HarnessError::Probe(format!("invalid IPC length {len}")));
    }
    let mut frame = Vec::with_capacity(4 + json.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&json);
    pipe.write_all(&frame)
        .and_then(|()| pipe.flush())
        .map_err(|e| HarnessError::Probe(format!("write IPC frame: {e}")))
}

pub(crate) fn read_ipc_frame<R: Read>(pipe: &mut R) -> Result<IpcEnvelope, HarnessError> {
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
    let env: IpcEnvelope = serde_json::from_slice(&buf)
        .map_err(|e| HarnessError::Probe(format!("decode IPC frame: {e}")))?;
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
    use crate::ipc_types::{IpcPayload, IpcResponse};

    fn encode_test_frame(env: &IpcEnvelope) -> Vec<u8> {
        let json = serde_json::to_vec(env).unwrap_or_default();
        let mut out = (json.len() as u32).to_le_bytes().to_vec();
        out.extend_from_slice(&json);
        out
    }

    #[test]
    fn read_ipc_frame_rejects_mismatched_protocol_version() {
        let ok_env = IpcEnvelope {
            version: PROTOCOL_VERSION,
            request_id: 7,
            payload: IpcPayload::Response(IpcResponse::Pong),
        };
        let mut ok_cur = Cursor::new(encode_test_frame(&ok_env));
        let decoded = read_ipc_frame(&mut ok_cur);
        assert!(matches!(
            decoded,
            Ok(IpcEnvelope {
                version: PROTOCOL_VERSION,
                request_id: 7,
                payload: IpcPayload::Response(IpcResponse::Pong),
            })
        ));

        let bad_env = IpcEnvelope {
            version: 99,
            request_id: 7,
            payload: IpcPayload::Response(IpcResponse::Pong),
        };
        let mut bad_cur = Cursor::new(encode_test_frame(&bad_env));
        let err = read_ipc_frame(&mut bad_cur);
        assert!(matches!(
            err,
            Err(HarnessError::Probe(msg)) if msg.contains("99") && msg.contains("protocol version")
        ));
    }
}
