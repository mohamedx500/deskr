//! Overlapped named-pipe slot state machine for [`crate::ipc_server::WindowsIpcServer`].

use deskr_ipc::{
    ClientMode, IpcEnvelope, IpcError, IpcErrorCode, IpcPayload, IpcRequest, IpcResponse,
    MAX_FRAME_BYTES, PROTOCOL_VERSION, decode_wire_frame, encode_wire_frame,
};
use deskr_platform::PlatformError;
use windows::Win32::Foundation::{
    ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_TIMEOUT, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{
    CancelIoEx, GetOverlappedResult, GetOverlappedResultEx, OVERLAPPED,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::PCWSTR;

use crate::security::OwnedSecurityDescriptor;
use crate::win32_raii::{OwnedEvent, OwnedHandle};

pub(crate) const MAX_IPC_CLIENTS: usize = 8;
const PIPE_BUF_BYTES: u32 = 65_536;

pub(crate) enum SlotPhase {
    Connecting,
    ReadingHeader { buf: [u8; 4], offset: usize },
    ReadingBody { buf: Vec<u8>, offset: usize },
    ClosingAfterError { buf: [u8; 1] },
}

pub(crate) struct PipeSlot {
    pub(crate) client_id: u64,
    pub(crate) pipe: OwnedHandle,
    pub(crate) read_event: OwnedEvent,
    pub(crate) write_event: OwnedEvent,
    pub(crate) read_ov: Box<OVERLAPPED>,
    pub(crate) phase: SlotPhase,
    pub(crate) handshaked_mode: Option<ClientMode>,
}

impl PipeSlot {
    pub(crate) fn create(
        pipe_name_w: &[u16],
        sd: &OwnedSecurityDescriptor,
        first_instance: bool,
        client_id: u64,
    ) -> Result<Self, PlatformError> {
        let mut open_mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        if first_instance {
            open_mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        let pipe_mode =
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        let sa = sd.security_attributes();
        // SAFETY: `pipe_name_w` is NUL-terminated UTF-16 and `sa` points to a live `OwnedSecurityDescriptor`.
        let raw_handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(pipe_name_w.as_ptr()),
                open_mode,
                pipe_mode,
                MAX_IPC_CLIENTS as u32,
                PIPE_BUF_BYTES,
                PIPE_BUF_BYTES,
                0,
                Some(&sa),
            )
        };
        if raw_handle == INVALID_HANDLE_VALUE || raw_handle.is_invalid() {
            return Err(PlatformError::OperationFailed(
                "CreateNamedPipeW failed".into(),
            ));
        }
        let read_event = OwnedEvent::new_manual_reset(false)?;
        let write_event = OwnedEvent::new_manual_reset(false)?;
        let read_ov = Box::new(OVERLAPPED {
            hEvent: read_event.raw(),
            ..Default::default()
        });
        let mut slot = Self {
            client_id,
            pipe: OwnedHandle(raw_handle),
            read_event,
            write_event,
            read_ov,
            phase: SlotPhase::Connecting,
            handshaked_mode: None,
        };
        slot.arm_connect()?;
        Ok(slot)
    }

    pub(crate) fn cancel_pending_io(&self) {
        // SAFETY: `self.pipe.0` is an open overlapped named-pipe handle owned by this slot.
        if unsafe { CancelIoEx(self.pipe.0, Some(&*self.read_ov)) }.is_ok() {
            let mut n = 0u32;
            let ov: &OVERLAPPED = &self.read_ov;
            // SAFETY: `CancelIoEx` succeeded for `read_ov`; wait for completion before reusing it.
            let res = unsafe { GetOverlappedResult(self.pipe.0, ov, &mut n, true) };
            if let Err(err) = res
                && err.code() != ERROR_OPERATION_ABORTED.to_hresult()
            {
                tracing::debug!(error = %err, "GetOverlappedResult after CancelIoEx");
            }
        }
    }

    pub(crate) fn reset_and_rearm(&mut self, next_client_id: u64) {
        self.cancel_pending_io();
        // SAFETY: `self.pipe.0` is a server named-pipe handle; disconnects prior client cleanly.
        let _ = unsafe { DisconnectNamedPipe(self.pipe.0) };
        self.client_id = next_client_id;
        self.handshaked_mode = None;
        let _ = self.arm_connect();
    }

    pub(crate) fn arm_connect(&mut self) -> Result<(), PlatformError> {
        self.phase = SlotPhase::Connecting;
        self.read_event.reset()?;
        *self.read_ov = OVERLAPPED {
            hEvent: self.read_event.raw(),
            ..Default::default()
        };
        // SAFETY: `self.pipe.0` was opened with `FILE_FLAG_OVERLAPPED` and `read_ov` is heap-pinned.
        match unsafe { ConnectNamedPipe(self.pipe.0, Some(&mut *self.read_ov)) } {
            Ok(()) => self.read_event.set(),
            Err(err) if err.code() == ERROR_IO_PENDING.to_hresult() => Ok(()),
            Err(err) if err.code() == ERROR_PIPE_CONNECTED.to_hresult() => self.read_event.set(),
            Err(err) => Err(PlatformError::OperationFailed(format!(
                "ConnectNamedPipe failed: {err}"
            ))),
        }
    }

    pub(crate) fn arm_next_read(&mut self) -> Result<(), ()> {
        if self.read_event.reset().is_err() {
            return Err(());
        }
        *self.read_ov = OVERLAPPED {
            hEvent: self.read_event.raw(),
            ..Default::default()
        };
        let slice = match &mut self.phase {
            SlotPhase::Connecting => return Ok(()),
            SlotPhase::ReadingHeader { buf, offset } => &mut buf[*offset..],
            SlotPhase::ReadingBody { buf, offset } => &mut buf[*offset..],
            SlotPhase::ClosingAfterError { buf } => &mut buf[..],
        };
        // SAFETY: `slice` points to heap/struct memory pinned inside `self` until `GetOverlappedResult`/`CancelIoEx`.
        let res = unsafe { ReadFile(self.pipe.0, Some(slice), None, Some(&mut *self.read_ov)) };
        match res {
            Ok(()) => {
                let _ = self.read_event.set();
                Ok(())
            }
            Err(err) if err.code() == ERROR_IO_PENDING.to_hresult() => Ok(()),
            Err(_) => Err(()),
        }
    }

    pub(crate) fn write_frame_sync(&self, bytes: &[u8]) -> Result<(), PlatformError> {
        let mut written_total = 0usize;
        while written_total < bytes.len() {
            self.write_event.reset()?;
            let mut ov = OVERLAPPED {
                hEvent: self.write_event.raw(),
                ..Default::default()
            };
            let chunk = &bytes[written_total..];
            // SAFETY: `chunk` stays valid until `GetOverlappedResult(..., true)` completes below.
            let res = unsafe { WriteFile(self.pipe.0, Some(chunk), None, Some(&mut ov)) };
            if let Err(err) = res
                && err.code() != ERROR_IO_PENDING.to_hresult()
            {
                return Err(PlatformError::OperationFailed(format!(
                    "WriteFile(pipe) failed: {err}"
                )));
            }
            let mut transferred = 0u32;
            // SAFETY: Bounded 1500ms overlapped wait prevents hung IPC clients from stalling host/shutdown.
            let wait = unsafe {
                GetOverlappedResultEx(self.pipe.0, &ov, &mut transferred, 1500, false)
            };
            if let Err(err) = wait {
                if err.code() == WIN32_ERROR(WAIT_TIMEOUT.0).to_hresult() {
                    // SAFETY: Cancels pending write before draining overlapped completion.
                    let _ = unsafe { CancelIoEx(self.pipe.0, Some(&ov)) };
                    let mut dummy = 0u32;
                    // SAFETY: Waits for kernel release of stack `ov` before returning.
                    let _ = unsafe {
                        GetOverlappedResultEx(self.pipe.0, &ov, &mut dummy, 500, false)
                    };
                    return Err(PlatformError::OperationFailed(
                        "pipe write timed out after 1500ms".into(),
                    ));
                }
                return Err(PlatformError::OperationFailed(format!(
                    "GetOverlappedResultEx(write): {err}"
                )));
            }
            if transferred == 0 {
                return Err(PlatformError::OperationFailed(
                    "pipe write transferred 0 bytes".into(),
                ));
            }
            written_total += transferred as usize;
        }
        Ok(())
    }

    pub(crate) fn overlapped_transferred(&self) -> Result<u32, PlatformError> {
        let mut transferred = 0u32;
        // SAFETY: `self.read_event` signaled for `self.read_ov`.
        unsafe { GetOverlappedResult(self.pipe.0, &*self.read_ov, &mut transferred, false) }
            .map_err(|e| {
                PlatformError::OperationFailed(format!("GetOverlappedResult(read): {e}"))
            })?;
        Ok(transferred)
    }

    pub(crate) fn raw_pipe_handle(&self) -> HANDLE {
        self.pipe.0
    }
}

impl Drop for PipeSlot {
    fn drop(&mut self) {
        self.cancel_pending_io();
    }
}

pub(crate) enum FrameValidation {
    ForwardToHost(Vec<u8>),
    ImmediateReply(Vec<u8>),
}

pub(crate) fn validate_incoming_frame(
    slot: &mut PipeSlot,
    frame_bytes: Vec<u8>,
) -> FrameValidation {
    let env = match decode_wire_frame(&frame_bytes) {
        Ok(e) => e,
        Err(IpcError::VersionMismatch(v)) => {
            return FrameValidation::ImmediateReply(encode_err(
                0,
                IpcErrorCode::VersionMismatch,
                format!("unsupported protocol version {v} (expected {PROTOCOL_VERSION})"),
            ));
        }
        Err(e) => {
            return FrameValidation::ImmediateReply(encode_err(
                0,
                IpcErrorCode::Validation,
                format!("invalid IPC frame: {e}"),
            ));
        }
    };
    let req_id = env.request_id;
    let IpcPayload::Request(req) = env.payload else {
        return FrameValidation::ImmediateReply(encode_err(
            req_id,
            IpcErrorCode::Validation,
            "expected IpcPayload::Request".into(),
        ));
    };
    if let IpcRequest::Hello {
        client_version,
        min_supported_version,
        client_mode,
        ..
    } = req
    {
        if PROTOCOL_VERSION < min_supported_version || PROTOCOL_VERSION > client_version {
            return FrameValidation::ImmediateReply(encode_err(
                req_id,
                IpcErrorCode::VersionMismatch,
                format!("client version {client_version} incompatible with {PROTOCOL_VERSION}"),
            ));
        }
        slot.handshaked_mode = Some(client_mode);
        return FrameValidation::ForwardToHost(frame_bytes);
    }
    if slot.handshaked_mode.is_none() {
        return FrameValidation::ImmediateReply(encode_err(
            req_id,
            IpcErrorCode::Validation,
            "Hello handshake required before requests".into(),
        ));
    }
    FrameValidation::ForwardToHost(frame_bytes)
}

pub(crate) fn validate_body_len(len: u32) -> Result<usize, Vec<u8>> {
    if len == 0 {
        return Err(encode_err(
            0,
            IpcErrorCode::Validation,
            "zero-length frame".into(),
        ));
    }
    if len > MAX_FRAME_BYTES {
        return Err(encode_err(
            0,
            IpcErrorCode::Validation,
            format!("frame length {len} exceeds MAX_FRAME_BYTES ({MAX_FRAME_BYTES})"),
        ));
    }
    Ok(len as usize)
}

fn encode_err(request_id: u64, code: IpcErrorCode, message: String) -> Vec<u8> {
    let resp = IpcEnvelope::response(request_id, IpcResponse::Error { code, message });
    encode_wire_frame(&resp).unwrap_or_default()
}

#[cfg(test)]
#[path = "ipc_slot_tests.rs"]
mod tests;
