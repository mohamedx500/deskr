//! Length-prefixed JSON wire-frame types and reader/writer for `suite-core` `--host` probes.

use std::fs::File;
use std::io::{Read, Write};

use deskr_e2e_harness::HarnessError;
use serde::{Deserialize, Serialize};

pub(crate) const PROTOCOL_VERSION: u32 = 1;
const MAX_FRAME_BYTES: u32 = 1_048_576;

#[derive(Serialize)]
pub(crate) enum ClientMode {
    Cli,
}

#[derive(Serialize)]
pub(crate) enum IpcRequest {
    Hello {
        client_version: u32,
        min_supported_version: u32,
        client_mode: ClientMode,
        pid: u32,
    },
    Ping,
    Shutdown,
}

#[derive(Serialize)]
pub(crate) enum IpcReqPayload {
    Request(IpcRequest),
}

#[derive(Serialize)]
pub(crate) struct IpcReqEnvelope {
    pub(crate) version: u32,
    pub(crate) request_id: u64,
    pub(crate) payload: IpcReqPayload,
}

#[derive(Debug, Deserialize)]
pub(crate) struct IpcRespEnvelope {
    pub(crate) version: u32,
    pub(crate) request_id: u64,
    pub(crate) payload: IpcRespPayload,
}

#[derive(Debug, Deserialize)]
pub(crate) enum IpcRespPayload {
    Response(IpcResponse),
    Event(serde::de::IgnoredAny),
}

#[derive(Debug, Deserialize)]
pub(crate) enum IpcResponse {
    Welcome {
        server_version: u32,
        host_pid: u32,
        #[allow(dead_code)]
        safe_mode: bool,
    },
    Pong,
    Ack,
    Error {
        code: serde_json::Value,
        message: String,
    },
}

pub(crate) fn verify_welcome(
    resp: IpcResponse,
    expected_pid: Option<u32>,
) -> Result<(), HarnessError> {
    match resp {
        IpcResponse::Welcome {
            server_version: 1,
            host_pid,
            safe_mode: _,
        } if Some(host_pid) == expected_pid => Ok(()),
        IpcResponse::Error { code, message } => Err(HarnessError::Probe(format!(
            "Hello rejected by --host ({code:?}): {message}"
        ))),
        other => Err(HarnessError::Probe(format!(
            "unexpected Welcome or host_pid mismatch (expected {expected_pid:?}): {other:?}"
        ))),
    }
}

pub(crate) fn write_ipc_frame(
    pipe: &mut File,
    envelope: &IpcReqEnvelope,
) -> Result<(), HarnessError> {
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

pub(crate) fn read_ipc_frame<R: Read>(pipe: &mut R) -> Result<IpcRespEnvelope, HarnessError> {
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
    let env: IpcRespEnvelope = serde_json::from_slice(&buf)
        .map_err(|e| HarnessError::Probe(format!("decode IPC frame: {e}")))?;
    if env.version != PROTOCOL_VERSION {
        return Err(HarnessError::Probe(format!(
            "unsupported IPC protocol version {}",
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
    fn verify_welcome_rejects_foreign_host_pid() {
        let ok = IpcResponse::Welcome {
            server_version: 1,
            host_pid: 4242,
            safe_mode: false,
        };
        assert!(verify_welcome(ok, Some(4242)).is_ok());

        let foreign = IpcResponse::Welcome {
            server_version: 1,
            host_pid: 9999,
            safe_mode: false,
        };
        assert!(verify_welcome(foreign, Some(4242)).is_err());
    }

    #[test]
    fn read_ipc_frame_parses_welcome_and_rejects_bad_version() {
        let body = br#"{"version":1,"request_id":1,"payload":{"Response":{"Welcome":{"server_version":1,"host_pid":123,"safe_mode":false}}}}"#;
        let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
        bytes.extend_from_slice(body);
        let env = read_ipc_frame(&mut Cursor::new(bytes)).expect("decode welcome");
        assert_eq!(env.request_id, 1);
        assert!(matches!(
            env.payload,
            IpcRespPayload::Response(IpcResponse::Welcome {
                server_version: 1,
                host_pid: 123,
                safe_mode: false
            })
        ));

        let bad_body = br#"{"version":99,"request_id":1,"payload":{"Response":"Pong"}}"#;
        let mut bad_bytes = (bad_body.len() as u32).to_le_bytes().to_vec();
        bad_bytes.extend_from_slice(bad_body);
        assert!(read_ipc_frame(&mut Cursor::new(bad_bytes)).is_err());
    }
}
