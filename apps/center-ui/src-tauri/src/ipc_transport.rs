//! Bounded-timeout overlapped Win32 named-pipe client (`FILE_FLAG_OVERLAPPED` + `CancelIoEx`).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use deskr_ipc::{
    ClientMode, IpcEnvelope, IpcEvent, IpcPayload, IpcRequest, IpcResponse, MAX_FRAME_BYTES,
    PROTOCOL_VERSION, decode_wire_frame, encode_wire_frame, user_pipe_name,
};
use deskr_platform::PlatformError;
use deskr_platform_windows::security::current_user_sid;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_PIPE_BUSY, HANDLE, WAIT_TIMEOUT,
    WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResultEx, OVERLAPPED};
use windows::Win32::System::Pipes::{PeekNamedPipe, WaitNamedPipeW};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent};
use windows::core::PCWSTR;

/// Default hard per-request IPC timeout (`3000 ms`) so a stalled `--host` never freezes the UI.
pub const DEFAULT_IPC_TIMEOUT_MS: u32 = 3_000;

struct OwnedWinHandle(HANDLE);

// SAFETY: Win32 pipe and event kernel handles are valid across OS threads when synchronized via Mutex.
unsafe impl Send for OwnedWinHandle {}

impl Drop for OwnedWinHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Handle is uniquely owned by `OwnedWinHandle`.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Overlapped per-user named-pipe client with bounded I/O timeouts and event draining.
pub struct OverlappedIpcClient {
    pipe: OwnedWinHandle,
    io_event: OwnedWinHandle,
    next_request_id: u64,
    buffered_events: VecDeque<IpcEvent>,
}

impl OverlappedIpcClient {
    /// Connects to `\\.\pipe\deskr-<sid>-v1` and completes the `Hello -> Welcome` handshake.
    pub fn connect_default(connect_timeout_ms: u32) -> Result<Self, PlatformError> {
        let sid = current_user_sid()?;
        let pipe_name = user_pipe_name(&sid);
        let pipe = open_overlapped_pipe(&pipe_name, connect_timeout_ms)?;
        // SAFETY: Creates an unnamed manual-reset Win32 event for overlapped pipe I/O.
        let ev = unsafe { CreateEventW(None, true, false, None) }
            .map_err(|e| PlatformError::OperationFailed(format!("CreateEventW: {e}")))?;

        let mut client = Self {
            pipe,
            io_event: OwnedWinHandle(ev),
            next_request_id: 1,
            buffered_events: VecDeque::new(),
        };
        let hello = IpcRequest::Hello {
            client_version: PROTOCOL_VERSION,
            min_supported_version: PROTOCOL_VERSION,
            client_mode: ClientMode::Center,
            pid: std::process::id(),
        };
        match client.request(hello, connect_timeout_ms.max(1000))? {
            IpcResponse::Welcome { .. } => Ok(client),
            IpcResponse::Error { message, .. } => Err(PlatformError::OperationFailed(format!(
                "IPC handshake rejected: {message}"
            ))),
            other => Err(PlatformError::OperationFailed(format!(
                "unexpected handshake response: {other:?}"
            ))),
        }
    }

    /// Sends one typed [`IpcRequest`] and reads its response within `timeout_ms`.
    pub fn request(
        &mut self,
        req: IpcRequest,
        timeout_ms: u32,
    ) -> Result<IpcResponse, PlatformError> {
        let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
        let req_id = self.next_request_id;
        self.next_request_id = self.next_request_id.saturating_add(1);
        let wire = encode_wire_frame(&IpcEnvelope::request(req_id, req))
            .map_err(|e| PlatformError::OperationFailed(format!("encode IPC: {e}")))?;
        self.write_all_until(&wire, deadline)?;

        loop {
            let env = self.read_envelope_until(deadline)?;
            match env.payload {
                IpcPayload::Event(ev) => self.buffered_events.push_back(ev),
                IpcPayload::Response(resp) => {
                    if env.request_id != req_id {
                        return Err(PlatformError::OperationFailed(format!(
                            "IPC response request_id mismatch: expected {req_id}, got {}",
                            env.request_id
                        )));
                    }
                    return Ok(resp);
                }
                IpcPayload::Request(_) => {
                    return Err(PlatformError::OperationFailed(
                        "unexpected request frame from host".into(),
                    ));
                }
            }
        }
    }

    /// Non-blocking drain of buffered events plus any complete event frames waiting in the pipe.
    pub fn drain_available_events(&mut self) -> Result<Vec<IpcEvent>, PlatformError> {
        let mut out: Vec<IpcEvent> = self.buffered_events.drain(..).collect();
        loop {
            let mut avail = 0u32;
            // SAFETY: Peeks byte count in an open named pipe without blocking.
            unsafe { PeekNamedPipe(self.pipe.0, None, 0, None, Some(&raw mut avail), None) }
                .map_err(|e| PlatformError::OperationFailed(format!("PeekNamedPipe: {e}")))?;
            if avail < 4 {
                break;
            }
            let deadline = Instant::now() + Duration::from_millis(500);
            let env = self.read_envelope_until(deadline)?;
            if let IpcPayload::Event(ev) = env.payload {
                out.push(ev);
            }
        }
        Ok(out)
    }

    fn read_envelope_until(&mut self, deadline: Instant) -> Result<IpcEnvelope, PlatformError> {
        let mut hdr = [0u8; 4];
        self.read_exact_until(&mut hdr, deadline)?;
        let len = u32::from_le_bytes(hdr);
        if len == 0 || len > MAX_FRAME_BYTES {
            return Err(PlatformError::OperationFailed(format!(
                "invalid IPC frame length {len}"
            )));
        }
        let mut frame = vec![0u8; 4 + len as usize];
        frame[0..4].copy_from_slice(&hdr);
        self.read_exact_until(&mut frame[4..], deadline)?;
        decode_wire_frame(&frame)
            .map_err(|e| PlatformError::OperationFailed(format!("decode IPC frame: {e}")))
    }

    fn write_all_until(
        &mut self,
        mut slice: &[u8],
        deadline: Instant,
    ) -> Result<(), PlatformError> {
        while !slice.is_empty() {
            let n = self.overlapped_write(slice, remaining_ms(deadline)?)?;
            if n == 0 {
                return Err(PlatformError::OperationFailed(
                    "pipe closed on write".into(),
                ));
            }
            slice = &slice[n..];
        }
        Ok(())
    }

    fn read_exact_until(
        &mut self,
        mut slice: &mut [u8],
        deadline: Instant,
    ) -> Result<(), PlatformError> {
        while !slice.is_empty() {
            let n = self.overlapped_read(slice, remaining_ms(deadline)?)?;
            if n == 0 {
                return Err(PlatformError::OperationFailed("pipe closed on read".into()));
            }
            slice = &mut slice[n..];
        }
        Ok(())
    }

    fn overlapped_write(&mut self, buf: &[u8], timeout_ms: u32) -> Result<usize, PlatformError> {
        // SAFETY: Resets owned manual-reset event before issuing overlapped write.
        let _ = unsafe { ResetEvent(self.io_event.0) };
        let mut ov = OVERLAPPED {
            hEvent: self.io_event.0,
            ..Default::default()
        };
        // SAFETY: `self.pipe.0` was opened with `FILE_FLAG_OVERLAPPED`; pass `None` for byte count
        // and retrieve exact transferred bytes via `GetOverlappedResultEx` per Win32 contract.
        let res = unsafe { WriteFile(self.pipe.0, Some(buf), None, Some(&raw mut ov)) };
        self.finish_overlapped(res, &mut ov, timeout_ms, "WriteFile")
    }

    fn overlapped_read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, PlatformError> {
        // SAFETY: Resets owned manual-reset event before issuing overlapped read.
        let _ = unsafe { ResetEvent(self.io_event.0) };
        let mut ov = OVERLAPPED {
            hEvent: self.io_event.0,
            ..Default::default()
        };
        // SAFETY: `self.pipe.0` was opened with `FILE_FLAG_OVERLAPPED`; pass `None` for byte count
        // and retrieve exact transferred bytes via `GetOverlappedResultEx` per Win32 contract.
        let res = unsafe { ReadFile(self.pipe.0, Some(buf), None, Some(&raw mut ov)) };
        self.finish_overlapped(res, &mut ov, timeout_ms, "ReadFile")
    }

    fn finish_overlapped(
        &self,
        res: windows::core::Result<()>,
        ov: &mut OVERLAPPED,
        timeout_ms: u32,
        op: &'static str,
    ) -> Result<usize, PlatformError> {
        match res {
            Ok(()) => {
                let mut done = 0u32;
                // SAFETY: Synchronous overlapped completion; retrieve exact transferred byte count.
                unsafe { GetOverlappedResultEx(self.pipe.0, ov, &raw mut done, 0, false) }
                    .map_err(|e| {
                        PlatformError::OperationFailed(format!("IPC {op} completion: {e}"))
                    })?;
                Ok(done as usize)
            }
            Err(err) if err.code() == ERROR_IO_PENDING.to_hresult() => {
                let mut done = 0u32;
                // SAFETY: Waits up to `timeout_ms` for overlapped pipe operation to complete.
                let wait = unsafe {
                    GetOverlappedResultEx(self.pipe.0, ov, &raw mut done, timeout_ms, false)
                };
                match wait {
                    Ok(()) => Ok(done as usize),
                    Err(werr) if werr.code() == WIN32_ERROR(WAIT_TIMEOUT.0).to_hresult() => {
                        // SAFETY: Cancels the pending I/O and waits for kernel release before `ov` leaves stack.
                        let _ = unsafe { CancelIoEx(self.pipe.0, Some(ov)) };
                        let mut dummy = 0u32;
                        // SAFETY: Ensures kernel no longer references stack `ov` before returning.
                        let _ = unsafe {
                            GetOverlappedResultEx(self.pipe.0, ov, &raw mut dummy, 1000, false)
                        };
                        Err(PlatformError::OperationFailed(format!(
                            "IPC {op} timed out after {timeout_ms}ms"
                        )))
                    }
                    Err(werr) => Err(PlatformError::OperationFailed(format!(
                        "IPC {op} failed: {werr}"
                    ))),
                }
            }
            Err(err) => Err(PlatformError::OperationFailed(format!(
                "IPC {op} error: {err}"
            ))),
        }
    }
}

fn remaining_ms(deadline: Instant) -> Result<u32, PlatformError> {
    let rem = deadline
        .saturating_duration_since(Instant::now())
        .as_millis();
    if rem == 0 {
        return Err(PlatformError::OperationFailed(
            "IPC request deadline exceeded".into(),
        ));
    }
    Ok(u32::try_from(rem).unwrap_or(u32::MAX))
}

fn open_overlapped_pipe(pipe_name: &str, timeout_ms: u32) -> Result<OwnedWinHandle, PlatformError> {
    const GENERIC_READ_FLAG: u32 = 0x8000_0000;
    const GENERIC_WRITE_FLAG: u32 = 0x4000_0000;
    let wide: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
    let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));

    loop {
        // SAFETY: Opens existing per-user named pipe with `FILE_FLAG_OVERLAPPED` for bounded timeouts.
        let res = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ_FLAG | GENERIC_WRITE_FLAG,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        match res {
            Ok(h) => return Ok(OwnedWinHandle(h)),
            Err(err) if err.code() == ERROR_PIPE_BUSY.to_hresult() => {
                let wait = remaining_ms(deadline)?;
                // SAFETY: Kernel-side wait until a pipe instance becomes free.
                if !unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), wait) }.as_bool() {
                    return Err(PlatformError::OperationFailed(format!(
                        "WaitNamedPipeW({pipe_name}) timed out"
                    )));
                }
            }
            Err(err) if err.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
                return Err(PlatformError::OperationFailed("host engine offline".into()));
            }
            Err(err) => {
                return Err(PlatformError::OperationFailed(format!(
                    "CreateFileW({pipe_name}) failed: {err}"
                )));
            }
        }
    }
}
