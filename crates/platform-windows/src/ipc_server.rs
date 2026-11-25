//! Single-thread overlapped SID-ACL named-pipe IPC server (`\\.\pipe\deskr-<sid>-v1`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use deskr_ipc::ClientMode;
use deskr_platform::{IpcServer, PendingIpcFrame, PlatformError};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};

use crate::ipc_slot::{
    FrameValidation, MAX_IPC_CLIENTS, PipeSlot, SlotPhase, validate_body_len,
    validate_incoming_frame,
};
use crate::security::{
    OwnedSecurityDescriptor, current_user_sid, hardened_user_sddl, query_kernel_object_dacl_sddl,
};
use crate::win32_raii::OwnedEvent;

struct OutboundReply {
    client_id: u64,
    frame_bytes: Vec<u8>,
}

/// Zero-idle-CPU overlapped named-pipe [`IpcServer`] bounded to `MAX_IPC_CLIENTS = 8`.
pub struct WindowsIpcServer {
    pipe_name: String,
    incoming_rx: mpsc::Receiver<PendingIpcFrame>,
    event_tx: mpsc::Sender<Vec<u8>>,
    outbound_wake: Arc<OwnedEvent>,
    stop_flag: Arc<AtomicBool>,
    stop_event: Arc<OwnedEvent>,
    thread: Option<JoinHandle<()>>,
    first_pipe_handle: HANDLE,
}

// SAFETY: `first_pipe_handle` is only inspected via `GetSecurityInfo` on the server's owning process while alive.
unsafe impl Send for WindowsIpcServer {}

impl WindowsIpcServer {
    /// Starts the SID-ACL overlapped named-pipe listener on `pipe_name` (`\\.\pipe\deskr-<sid>-v1`).
    pub fn start(
        pipe_name: impl Into<String>,
        ui_wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<Self, PlatformError> {
        let pipe_name = pipe_name.into();
        let sid = current_user_sid()?;
        let sddl = hardened_user_sddl(&sid);
        let pipe_w: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();

        let (incoming_tx, incoming_rx) = mpsc::channel();
        let (reply_tx, reply_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<isize, PlatformError>>(1);
        let outbound_wake = Arc::new(OwnedEvent::new_manual_reset(false)?);
        let stop_event = Arc::new(OwnedEvent::new_manual_reset(false)?);
        let stop_flag = Arc::new(AtomicBool::new(false));

        let init = ServerStartup {
            sddl,
            pipe_w,
            incoming_tx,
            reply_tx,
            reply_rx,
            event_rx,
            outbound_wake: Arc::clone(&outbound_wake),
            stop_event: Arc::clone(&stop_event),
            stop_flag: Arc::clone(&stop_flag),
            ui_wakeup,
        };
        let thread = thread::Builder::new()
            .name("deskr-ipc-srv".to_owned())
            .spawn(move || boot_and_run_server(init, ready_tx))
            .map_err(|e| PlatformError::OperationFailed(format!("spawn ipc thread: {e}")))?;

        let raw_first = match ready_rx.recv() {
            Ok(Ok(h)) => h,
            Ok(Err(e)) => {
                let _ = thread.join();
                return Err(e);
            }
            Err(_) => {
                let _ = thread.join();
                return Err(PlatformError::OperationFailed(
                    "IPC server thread exited during startup".into(),
                ));
            }
        };

        Ok(Self {
            pipe_name,
            incoming_rx,
            event_tx,
            outbound_wake,
            stop_flag,
            stop_event,
            thread: Some(thread),
            first_pipe_handle: HANDLE(raw_first as *mut std::ffi::c_void),
        })
    }

    /// Returns the bound Win32 pipe path.
    #[must_use]
    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    /// Returns the primary pipe instance handle (for DACL verification tests).
    #[must_use]
    pub const fn first_pipe_handle(&self) -> HANDLE {
        self.first_pipe_handle
    }

    /// Returns the kernel DACL SDDL string for the primary pipe instance.
    pub fn dacl_sddl(&self) -> Result<String, PlatformError> {
        query_kernel_object_dacl_sddl(self.first_pipe_handle)
    }

    /// Gracefully stops the IPC listener thread.
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = self.stop_event.set();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WindowsIpcServer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl IpcServer for WindowsIpcServer {
    fn drain_frames(&mut self) -> Vec<PendingIpcFrame> {
        self.incoming_rx.try_iter().collect()
    }

    fn broadcast_event_frame(&mut self, event_frame_bytes: Vec<u8>) -> Result<(), PlatformError> {
        self.event_tx
            .send(event_frame_bytes)
            .map_err(|_| PlatformError::OperationFailed("IPC server stopped".into()))?;
        self.outbound_wake.set()
    }
}

struct ServerStartup {
    sddl: String,
    pipe_w: Vec<u16>,
    incoming_tx: mpsc::Sender<PendingIpcFrame>,
    reply_tx: mpsc::Sender<OutboundReply>,
    reply_rx: mpsc::Receiver<OutboundReply>,
    event_rx: mpsc::Receiver<Vec<u8>>,
    outbound_wake: Arc<OwnedEvent>,
    stop_event: Arc<OwnedEvent>,
    stop_flag: Arc<AtomicBool>,
    ui_wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
}

struct ServerThreadCtx {
    slots: Vec<PipeSlot>,
    incoming_tx: mpsc::Sender<PendingIpcFrame>,
    reply_tx: mpsc::Sender<OutboundReply>,
    reply_rx: mpsc::Receiver<OutboundReply>,
    event_rx: mpsc::Receiver<Vec<u8>>,
    outbound_wake: Arc<OwnedEvent>,
    stop_event: Arc<OwnedEvent>,
    stop_flag: Arc<AtomicBool>,
    ui_wakeup: Option<Arc<dyn Fn() + Send + Sync>>,
    next_client_id: u64,
}

fn boot_and_run_server(
    init: ServerStartup,
    ready_tx: mpsc::SyncSender<Result<isize, PlatformError>>,
) {
    let sd = match OwnedSecurityDescriptor::from_sddl(&init.sddl) {
        Ok(sd) => sd,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };
    let mut slots = Vec::with_capacity(MAX_IPC_CLIENTS);
    for idx in 0..MAX_IPC_CLIENTS {
        match PipeSlot::create(&init.pipe_w, &sd, idx == 0, (idx + 1) as u64) {
            Ok(slot) => slots.push(slot),
            Err(e) => {
                let _ = ready_tx.send(Err(e));
                return;
            }
        }
    }
    let first = slots[0].raw_pipe_handle().0 as isize;
    let _ = ready_tx.send(Ok(first));
    let ctx = ServerThreadCtx {
        slots,
        incoming_tx: init.incoming_tx,
        reply_tx: init.reply_tx,
        reply_rx: init.reply_rx,
        event_rx: init.event_rx,
        outbound_wake: init.outbound_wake,
        stop_event: init.stop_event,
        stop_flag: init.stop_flag,
        ui_wakeup: init.ui_wakeup,
        next_client_id: (MAX_IPC_CLIENTS + 1) as u64,
    };
    run_server_loop(ctx);
}

fn run_server_loop(mut ctx: ServerThreadCtx) {
    while !ctx.stop_flag.load(Ordering::SeqCst) {
        let mut handles = Vec::with_capacity(2 + ctx.slots.len());
        handles.push(ctx.stop_event.raw());
        handles.push(ctx.outbound_wake.raw());
        for slot in &ctx.slots {
            handles.push(slot.read_event.raw());
        }
        // SAFETY: All event handles remain valid inside `ctx` for the duration of the wait.
        let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        let idx = wait.0.saturating_sub(WAIT_OBJECT_0.0) as usize;
        if idx == 0 || idx >= handles.len() {
            break;
        }
        if idx == 1 {
            flush_outbound(&mut ctx);
        } else {
            let slot_idx = idx - 2;
            process_slot_io(&mut ctx, slot_idx);
        }
    }
    for slot in &ctx.slots {
        slot.cancel_pending_io();
    }
}

fn flush_outbound(ctx: &mut ServerThreadCtx) {
    let _ = ctx.outbound_wake.reset();
    for reply in ctx.reply_rx.try_iter().collect::<Vec<_>>() {
        if let Some(idx) = ctx
            .slots
            .iter()
            .position(|s| s.client_id == reply.client_id)
            && ctx.slots[idx].write_frame_sync(&reply.frame_bytes).is_err()
        {
            reset_slot(ctx, idx);
        }
    }
    for ev_bytes in ctx.event_rx.try_iter().collect::<Vec<_>>() {
        for idx in 0..ctx.slots.len() {
            if ctx.slots[idx].handshaked_mode == Some(ClientMode::Center)
                && ctx.slots[idx].write_frame_sync(&ev_bytes).is_err()
            {
                reset_slot(ctx, idx);
            }
        }
    }
}

fn process_slot_io(ctx: &mut ServerThreadCtx, slot_idx: usize) {
    let slot = &mut ctx.slots[slot_idx];
    let Ok(bytes) = slot.overlapped_transferred() else {
        reset_slot(ctx, slot_idx);
        return;
    };

    match std::mem::replace(&mut slot.phase, SlotPhase::Connecting) {
        SlotPhase::Connecting => {
            slot.phase = SlotPhase::ReadingHeader {
                buf: [0u8; 4],
                offset: 0,
            };
            arm_read_or_reset(ctx, slot_idx);
        }
        SlotPhase::ReadingHeader { buf, offset } => {
            handle_reading_header(ctx, slot_idx, buf, offset, bytes);
        }
        SlotPhase::ReadingBody { buf, offset } => {
            handle_reading_body(ctx, slot_idx, buf, offset, bytes);
        }
        SlotPhase::ClosingAfterError { .. } => {
            reset_slot(ctx, slot_idx);
        }
    }
}

fn handle_reading_header(
    ctx: &mut ServerThreadCtx,
    slot_idx: usize,
    buf: [u8; 4],
    mut offset: usize,
    bytes: u32,
) {
    if bytes == 0 {
        reset_slot(ctx, slot_idx);
        return;
    }
    offset += bytes as usize;
    let slot = &mut ctx.slots[slot_idx];
    if offset < 4 {
        slot.phase = SlotPhase::ReadingHeader { buf, offset };
        arm_read_or_reset(ctx, slot_idx);
        return;
    }
    let len = u32::from_le_bytes(buf);
    match validate_body_len(len) {
        Ok(body_len) => {
            slot.phase = SlotPhase::ReadingBody {
                buf: vec![0u8; body_len],
                offset: 0,
            };
            arm_read_or_reset(ctx, slot_idx);
        }
        Err(err_frame) => {
            let _ = slot.write_frame_sync(&err_frame);
            slot.handshaked_mode = None;
            slot.phase = SlotPhase::ClosingAfterError { buf: [0u8; 1] };
            arm_read_or_reset(ctx, slot_idx);
        }
    }
}

fn handle_reading_body(
    ctx: &mut ServerThreadCtx,
    slot_idx: usize,
    buf: Vec<u8>,
    mut offset: usize,
    bytes: u32,
) {
    if bytes == 0 {
        reset_slot(ctx, slot_idx);
        return;
    }
    offset += bytes as usize;
    if offset < buf.len() {
        ctx.slots[slot_idx].phase = SlotPhase::ReadingBody { buf, offset };
        arm_read_or_reset(ctx, slot_idx);
        return;
    }
    handle_completed_body(ctx, slot_idx, buf);
}

fn arm_read_or_reset(ctx: &mut ServerThreadCtx, slot_idx: usize) {
    if ctx.slots[slot_idx].arm_next_read().is_err() {
        reset_slot(ctx, slot_idx);
    }
}

fn reset_slot(ctx: &mut ServerThreadCtx, slot_idx: usize) {
    let next_id = ctx.next_client_id;
    ctx.next_client_id += 1;
    ctx.slots[slot_idx].reset_and_rearm(next_id);
}

fn handle_completed_body(ctx: &mut ServerThreadCtx, slot_idx: usize, body: Vec<u8>) {
    let slot = &mut ctx.slots[slot_idx];
    let mut full = Vec::with_capacity(4 + body.len());
    full.extend_from_slice(&(body.len() as u32).to_le_bytes());
    full.extend_from_slice(&body);

    match validate_incoming_frame(slot, full) {
        FrameValidation::ImmediateReply(reply) => {
            let _ = slot.write_frame_sync(&reply);
        }
        FrameValidation::ForwardToHost(frame_bytes) => {
            let client_id = slot.client_id;
            let reply_tx = ctx.reply_tx.clone();
            let wake_handle = Arc::clone(&ctx.outbound_wake);
            let (bridge_tx, bridge_rx) = mpsc::sync_channel::<Vec<u8>>(1);
            let pending = PendingIpcFrame::new(
                client_id,
                frame_bytes,
                bridge_tx,
                Box::new(move || {
                    if let Ok(bytes) = bridge_rx.try_recv() {
                        let _ = reply_tx.send(OutboundReply {
                            client_id,
                            frame_bytes: bytes,
                        });
                        let _ = wake_handle.set();
                    }
                }),
            );
            if ctx.incoming_tx.send(pending).is_ok()
                && let Some(wake) = &ctx.ui_wakeup
            {
                wake();
            }
        }
    }
    ctx.slots[slot_idx].phase = SlotPhase::ReadingHeader {
        buf: [0u8; 4],
        offset: 0,
    };
    arm_read_or_reset(ctx, slot_idx);
}
