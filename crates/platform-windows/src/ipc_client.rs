//! Synchronous SID-ACL named-pipe IPC client using `WaitNamedPipeW` (zero `thread::sleep`).

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use deskr_ipc::{
    ClientMode, IpcEnvelope, IpcPayload, IpcRequest, IpcResponse, PROTOCOL_VERSION,
    decode_wire_frame, encode_wire_frame, read_frame, write_frame,
};
use deskr_platform::{IpcClient, PlatformError};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::core::PCWSTR;

use crate::security::current_user_sid;
use crate::win32_raii::OwnedHandle;

/// Named-pipe client connected to `--host` (`\\.\pipe\deskr-<sid>-v1`).
pub struct WindowsIpcClient {
    pipe: OwnedHandle,
    next_request_id: u64,
    buffered_events: VecDeque<Vec<u8>>,
}

impl WindowsIpcClient {
    /// Connects to the current user's `--host` pipe and completes the `Hello -> Welcome` handshake.
    pub fn connect_default(mode: ClientMode, timeout_ms: u32) -> Result<Self, PlatformError> {
        let sid = current_user_sid()?;
        let name = deskr_ipc::user_pipe_name(&sid);
        Self::connect(&name, mode, timeout_ms)
    }

    /// Connects to `pipe_name` using `WaitNamedPipeW` on `ERROR_PIPE_BUSY` and performs `Hello`.
    pub fn connect(
        pipe_name: &str,
        mode: ClientMode,
        timeout_ms: u32,
    ) -> Result<Self, PlatformError> {
        let handle = open_pipe_with_wait(pipe_name, timeout_ms)?;
        let mut client = Self {
            pipe: handle,
            next_request_id: 1,
            buffered_events: VecDeque::new(),
        };
        let hello = IpcRequest::Hello {
            client_version: PROTOCOL_VERSION,
            min_supported_version: PROTOCOL_VERSION,
            client_mode: mode,
            pid: std::process::id(),
        };
        match client.request(hello)? {
            IpcResponse::Welcome { .. } => Ok(client),
            IpcResponse::Error { message, .. } => Err(PlatformError::OperationFailed(format!(
                "IPC handshake rejected: {message}"
            ))),
            other => Err(PlatformError::OperationFailed(format!(
                "unexpected handshake response: {other:?}"
            ))),
        }
    }

    /// Sends a typed [`IpcRequest`] and returns the matching [`IpcResponse`], buffering any interleaved events.
    pub fn request(&mut self, req: IpcRequest) -> Result<IpcResponse, PlatformError> {
        let req_id = self.next_request_id;
        self.next_request_id = self.next_request_id.saturating_add(1);
        let env = IpcEnvelope::request(req_id, req);
        let req_bytes = encode_wire_frame(&env)
            .map_err(|e| PlatformError::OperationFailed(format!("encode IPC request: {e}")))?;
        let resp_bytes = self.send_and_recv_frame(&req_bytes)?;
        let resp_env = decode_wire_frame(&resp_bytes)
            .map_err(|e| PlatformError::OperationFailed(format!("decode IPC response: {e}")))?;
        match resp_env.payload {
            IpcPayload::Response(resp) => Ok(resp),
            other => Err(PlatformError::OperationFailed(format!(
                "expected IpcResponse, got {other:?}"
            ))),
        }
    }
}

impl IpcClient for WindowsIpcClient {
    fn send_and_recv_frame(
        &mut self,
        request_frame_bytes: &[u8],
    ) -> Result<Vec<u8>, PlatformError> {
        let env = decode_wire_frame(request_frame_bytes)
            .map_err(|e| PlatformError::OperationFailed(format!("invalid outgoing frame: {e}")))?;
        let mut adapter = PipeStream(self.pipe.0);
        write_frame(&mut adapter, &env)
            .map_err(|e| PlatformError::OperationFailed(format!("pipe write error: {e}")))?;
        loop {
            let incoming = read_frame(&mut adapter)
                .map_err(|e| PlatformError::OperationFailed(format!("pipe read error: {e}")))?;
            let encoded = encode_wire_frame(&incoming)
                .map_err(|e| PlatformError::OperationFailed(format!("re-encode frame: {e}")))?;
            match incoming.payload {
                IpcPayload::Event(_) => self.buffered_events.push_back(encoded),
                IpcPayload::Response(_) | IpcPayload::Request(_) => return Ok(encoded),
            }
        }
    }

    fn try_recv_event_frame(&mut self) -> Result<Option<Vec<u8>>, PlatformError> {
        Ok(self.buffered_events.pop_front())
    }
}

fn open_pipe_with_wait(pipe_name: &str, timeout_ms: u32) -> Result<OwnedHandle, PlatformError> {
    const GENERIC_READ_FLAG: u32 = 0x8000_0000;
    const GENERIC_WRITE_FLAG: u32 = 0x4000_0000;
    let wide: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));

    loop {
        // SAFETY: `wide` is NUL-terminated UTF-16 opening an existing named pipe.
        let res = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ_FLAG | GENERIC_WRITE_FLAG,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        match res {
            Ok(h) => return Ok(OwnedHandle(h)),
            Err(err) if err.code() == ERROR_PIPE_BUSY.to_hresult() => {
                let rem = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis();
                let wait_ms = u32::try_from(rem).unwrap_or(u32::MAX);
                if wait_ms == 0 {
                    return Err(PlatformError::OperationFailed(format!(
                        "timed out waiting for busy pipe {pipe_name}"
                    )));
                }
                // SAFETY: Kernel-side wait until a pipe instance becomes available or `wait_ms` expires.
                if !unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), wait_ms) }.as_bool() {
                    return Err(PlatformError::OperationFailed(format!(
                        "WaitNamedPipeW({pipe_name}) timed out"
                    )));
                }
            }
            Err(err) if err.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
                return Err(PlatformError::OperationFailed(format!(
                    "pipe not found: {pipe_name}"
                )));
            }
            Err(err) => {
                return Err(PlatformError::OperationFailed(format!(
                    "CreateFileW({pipe_name}) failed: {err}"
                )));
            }
        }
    }
}

struct PipeStream(HANDLE);

impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut read_bytes = 0u32;
        // SAFETY: `self.0` is an open synchronous pipe handle and `buf` is writable.
        unsafe { ReadFile(self.0, Some(buf), Some(&raw mut read_bytes), None) }
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(read_bytes as usize)
    }
}

impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut written = 0u32;
        // SAFETY: `self.0` is an open synchronous pipe handle and `buf` is readable.
        unsafe { WriteFile(self.0, Some(buf), Some(&raw mut written), None) }
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(written as usize)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
