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
            "unsupported IPC protocol version {}",
            env.version
        )));
    }
    Ok(env)
}
