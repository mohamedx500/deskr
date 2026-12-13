//! Zero-polling event-driven `OVERLAPPED` Named Pipe client running inside `explorer.exe` /
//! `StartMenuExperienceHost.exe`.
//!
//! Parks at 0.000% idle CPU in `WaitForMultipleObjects([read_event, wake_event], FALSE, INFINITE)`
//! and wakes in < 1 ms on:
//! - Incoming host commands (`DumpTree`, `InspectElement`, `ApplyRules`, `ReapplyActive`, `RevertAll`, `Detach`)
//! - Visual tree additions (`OnVisualTreeChange` -> `wake_event`)
//! - Pipe disconnect / host crash or `TerminateProcess` (`ERROR_BROKEN_PIPE` -> automatic `RevertAll`!)
//! - `IObjectWithSite::SetSite(null)` shutdown signal

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, HANDLE, HMODULE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::LibraryLoader::{
    FreeLibraryAndExitThread, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW,
};
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcessId, INFINITE, ResetEvent, WaitForMultipleObjects,
};
use windows::core::PCWSTR;

use crate::brush_ops::probe_acrylic_diagnostics;
use crate::com_site::{ACTIVE_OBJECTS, release_site_ref};
use crate::protocol::{
    ApplyTimingsUs, MAX_FRAME_BYTES, TapHello, TapInitPayload, XamlCommand, XamlResponse,
};
use crate::styler::{SharedStyler, go_to_visual_state, invoke_ui_element};
use crate::ui_dispatch::UiDispatcherSlot;
use crate::xaml_om::{ComPtr, IVisualTreeService3Vtbl, IXamlDiagnosticsVtbl, to_wide};

struct RawSiteTransfer {
    site_raw: *mut c_void,
    cb_raw: *mut c_void,
}

// SAFETY: Transferred once to the MTA worker thread holding an owned COM refcount.
unsafe impl Send for RawSiteTransfer {}

struct OwnedEvent(HANDLE);

impl OwnedEvent {
    fn create(manual_reset: bool) -> Option<Self> {
        // SAFETY: Creates an unnamed local Win32 event handle.
        unsafe { CreateEventW(None, manual_reset, false, PCWSTR::null()) }
            .ok()
            .map(Self)
    }
}

impl Drop for OwnedEvent {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closes owned Win32 event handle once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Spawns the event-driven worker thread that advises the XAML visual tree and connects to Deskr's pipe.
///
/// # Safety
/// `site_raw` and `cb_raw` must be live COM pointers belonging to a refcounted `DeskrTapSite`.
#[allow(clippy::too_many_arguments)]
pub unsafe fn spawn_pipe_worker(
    init_data: String,
    diag: Arc<ComPtr<IXamlDiagnosticsVtbl>>,
    vts: Arc<ComPtr<IVisualTreeService3Vtbl>>,
    site_raw: *mut c_void,
    cb_raw: *mut c_void,
    styler: Arc<SharedStyler>,
    dispatcher: Arc<UiDispatcherSlot>,
    shutdown: Arc<AtomicBool>,
) {
    ACTIVE_OBJECTS.fetch_add(1, Ordering::AcqRel);

    let mut pinned_mod = HMODULE::default();
    let pin_addr = spawn_pipe_worker as *const () as *const u16;
    // SAFETY: `pin_addr` points to code inside this DLL module.
    let pinned = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            PCWSTR(pin_addr),
            &raw mut pinned_mod,
        )
        .is_ok()
    };
    let pinned_raw = if pinned { pinned_mod.0 as usize } else { 0 };
    let transfer = RawSiteTransfer { site_raw, cb_raw };

    let spawned = std::thread::Builder::new()
        .name("deskr-xaml-tap".to_owned())
        .spawn(move || {
            let _ = catch_unwind(AssertUnwindSafe(move || {
                run_worker_session(init_data, diag, vts, transfer, styler, dispatcher, shutdown);
            }));
            ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
            if pinned_raw != 0 {
                // SAFETY: All Rust locals above are dropped; releases our extra module ref and exits thread.
                unsafe { FreeLibraryAndExitThread(HMODULE(pinned_raw as *mut c_void), 0) };
            }
        });

    if spawned.is_err() {
        ACTIVE_OBJECTS.fetch_sub(1, Ordering::AcqRel);
        // SAFETY: Release the ref transferred for the thread that failed to spawn.
        unsafe { release_site_ref(site_raw) };
    }
}

fn run_worker_session(
    init_data: String,
    diag: Arc<ComPtr<IXamlDiagnosticsVtbl>>,
    vts: Arc<ComPtr<IVisualTreeService3Vtbl>>,
    transfer: RawSiteTransfer,
    styler: Arc<SharedStyler>,
    dispatcher: Arc<UiDispatcherSlot>,
    shutdown: Arc<AtomicBool>,
) {
    // SAFETY: Initializes COM MTA on this worker thread.
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();

    let payload: TapInitPayload = match serde_json::from_str(&init_data) {
        Ok(p) => p,
        Err(_) => {
            teardown(&diag, &vts, &transfer, &styler, &dispatcher, false);
            if com_ok {
                // SAFETY: Matches `CoInitializeEx` above.
                unsafe { CoUninitialize() };
            }
            return;
        }
    };

    // SAFETY: `vts` and `transfer.cb_raw` are valid live COM pointers.
    let advised =
        unsafe { (vts.vtbl().AdviseVisualTreeChange)(vts.as_raw(), transfer.cb_raw) }.is_ok();

    if let (Some(pipe), Some(read_ev), Some(write_ev), Some(wake_ev)) = (
        connect_pipe_with_retry(&payload.pipe_name, &shutdown),
        OwnedEvent::create(true),
        OwnedEvent::create(true),
        OwnedEvent::create(false),
    ) {
        styler.set_wake_event(wake_ev.0.0 as usize);
        let hello = TapHello {
            session_token: payload.session_token,
            // SAFETY: Queries current process ID (`explorer.exe` or `StartMenuExperienceHost.exe`).
            pid: unsafe { GetCurrentProcessId() },
            target_kind: payload.target_kind,
            process_name: current_exe_basename(),
        };
        if write_frame_ov(pipe, write_ev.0, &hello).is_ok() {
            serve_pipe_loop(
                pipe,
                read_ev.0,
                write_ev.0,
                wake_ev.0,
                &diag,
                &vts,
                &styler,
                &dispatcher,
                &shutdown,
            );
        }
        styler.set_wake_event(0);
        // SAFETY: Cancels any pending I/O before closing pipe handle.
        let _ = unsafe { CancelIoEx(pipe, None) };
        // SAFETY: Closes owned pipe handle.
        let _ = unsafe { CloseHandle(pipe) };
    }

    // ALWAYS restore all original XAML properties on XAML UI thread & Unadvise on exit or disconnect!
    teardown(&diag, &vts, &transfer, &styler, &dispatcher, advised);

    if com_ok {
        // SAFETY: Matches `CoInitializeEx` on this worker thread.
        unsafe { CoUninitialize() };
    }
}

#[allow(clippy::too_many_arguments)]
fn serve_pipe_loop(
    pipe: HANDLE,
    read_ev: HANDLE,
    write_ev: HANDLE,
    wake_ev: HANDLE,
    diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
    vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    styler: &Arc<SharedStyler>,
    dispatcher: &Arc<UiDispatcherSlot>,
    shutdown: &AtomicBool,
) {
    while !shutdown.load(Ordering::Acquire) {
        let cmd: XamlCommand =
            match read_frame_event_driven(pipe, read_ev, wake_ev, shutdown, || {
                let d = Arc::clone(diag);
                let v = Arc::clone(vts);
                let s = Arc::clone(styler);
                let _ = dispatcher.run_on_ui_thread(move || s.apply_pending_new_nodes(&d, &v));
            }) {
                Ok(c) => c,
                Err(_) => break,
            };

        let (resp, should_detach) = dispatch_command(cmd, diag, vts, styler, dispatcher);
        if write_frame_ov(pipe, write_ev, &resp).is_err() || should_detach {
            break;
        }
    }
}

fn read_frame_event_driven<T, F>(
    pipe: HANDLE,
    read_ev: HANDLE,
    wake_ev: HANDLE,
    shutdown: &AtomicBool,
    mut on_wake: F,
) -> Result<T, String>
where
    T: for<'de> Deserialize<'de>,
    F: FnMut(),
{
    let mut len_buf = [0u8; 4];
    read_exact_ov(
        pipe,
        read_ev,
        Some(wake_ev),
        shutdown,
        &mut len_buf,
        &mut on_wake,
    )?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(format!("invalid frame length {len}"));
    }
    let mut payload = vec![0u8; len];
    read_exact_ov(pipe, read_ev, None, shutdown, &mut payload, &mut on_wake)?;
    serde_json::from_slice(&payload).map_err(|e| format!("json decode: {e}"))
}

fn read_exact_ov<F>(
    pipe: HANDLE,
    read_ev: HANDLE,
    wake_ev: Option<HANDLE>,
    shutdown: &AtomicBool,
    mut buf: &mut [u8],
    on_wake: &mut F,
) -> Result<(), String>
where
    F: FnMut(),
{
    while !buf.is_empty() {
        if shutdown.load(Ordering::Acquire) {
            return Err("shutdown requested".to_owned());
        }
        // SAFETY: Resets manual-reset event before issuing overlapped `ReadFile`.
        let _ = unsafe { ResetEvent(read_ev) };
        let mut ov = OVERLAPPED {
            hEvent: read_ev,
            ..Default::default()
        };
        // SAFETY: `pipe` was opened with `FILE_FLAG_OVERLAPPED`; pass `None` for byte count and
        // retrieve transferred bytes via `GetOverlappedResult` per Win32 overlapped I/O contract.
        let res = unsafe { ReadFile(pipe, Some(buf), None, Some(&raw mut ov)) };
        let n = match res {
            Ok(()) => {
                let mut transferred = 0u32;
                // SAFETY: Synchronous overlapped completion; retrieve exact transferred count.
                unsafe { GetOverlappedResult(pipe, &raw const ov, &raw mut transferred, false) }
                    .map_err(|e| format!("GetOverlappedResult(read immediate): {e}"))?;
                transferred
            }
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                loop {
                    let wait_rc = if let Some(wev) = wake_ev {
                        let handles = [read_ev, wev];
                        // SAFETY: Kernel wait at 0% CPU on `[read_ev, wake_ev]`.
                        unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }
                    } else {
                        let handles = [read_ev];
                        // SAFETY: Kernel wait for remaining payload bytes.
                        unsafe { WaitForMultipleObjects(&handles, false, INFINITE) }
                    };
                    if wait_rc == WAIT_OBJECT_0 {
                        let mut transferred = 0u32;
                        // SAFETY: `read_ev` signaled completion of `ov`.
                        unsafe {
                            GetOverlappedResult(pipe, &raw const ov, &raw mut transferred, false)
                        }
                        .map_err(|e| format!("GetOverlappedResult(read): {e}"))?;
                        break transferred;
                    } else if wait_rc.0 == WAIT_OBJECT_0.0 + 1 {
                        if shutdown.load(Ordering::Acquire) {
                            // SAFETY: Cancels pending `ov` BEFORE returning so `buf`/`ov` aren't written after drop!
                            let _ = unsafe { CancelIoEx(pipe, Some(&raw const ov)) };
                            let mut ignored = 0u32;
                            let _ = unsafe {
                                GetOverlappedResult(pipe, &raw const ov, &raw mut ignored, true)
                            };
                            return Err("shutdown signaled".to_owned());
                        }
                        on_wake();
                    } else {
                        // SAFETY: Cancels pending `ov` before unwinding buffer on wait error.
                        let _ = unsafe { CancelIoEx(pipe, Some(&raw const ov)) };
                        let mut ignored = 0u32;
                        let _ = unsafe {
                            GetOverlappedResult(pipe, &raw const ov, &raw mut ignored, true)
                        };
                        return Err(format!("WaitForMultipleObjects failed: {}", wait_rc.0));
                    }
                }
            }
            Err(e) => return Err(format!("ReadFile: {e}")),
        };
        if n == 0 {
            return Err("pipe closed (EOF)".to_owned());
        }
        buf = &mut buf[n as usize..];
    }
    Ok(())
}

fn write_frame_ov<T: Serialize>(pipe: HANDLE, write_ev: HANDLE, msg: &T) -> Result<(), String> {
    let payload = serde_json::to_vec(msg).map_err(|e| format!("json encode: {e}"))?;
    if payload.len() > MAX_FRAME_BYTES {
        return Err(format!("frame exceeds {MAX_FRAME_BYTES} bytes"));
    }
    let len_bytes = (payload.len() as u32).to_le_bytes();
    write_all_ov(pipe, write_ev, &len_bytes)?;
    write_all_ov(pipe, write_ev, &payload)
}

fn write_all_ov(pipe: HANDLE, write_ev: HANDLE, mut buf: &[u8]) -> Result<(), String> {
    while !buf.is_empty() {
        // SAFETY: Resets manual-reset event before issuing overlapped `WriteFile`.
        let _ = unsafe { ResetEvent(write_ev) };
        let mut ov = OVERLAPPED {
            hEvent: write_ev,
            ..Default::default()
        };
        // SAFETY: `pipe` was opened with `FILE_FLAG_OVERLAPPED`; pass `None` for byte count and
        // retrieve transferred bytes via `GetOverlappedResult` per Win32 overlapped I/O contract.
        let res = unsafe { WriteFile(pipe, Some(buf), None, Some(&raw mut ov)) };
        let n = match res {
            Ok(()) => {
                let mut transferred = 0u32;
                // SAFETY: Synchronous overlapped completion; retrieve exact transferred count.
                unsafe { GetOverlappedResult(pipe, &raw const ov, &raw mut transferred, false) }
                    .map_err(|e| format!("GetOverlappedResult(write immediate): {e}"))?;
                transferred
            }
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                let mut transferred = 0u32;
                // SAFETY: Blocks until overlapped write completes.
                unsafe { GetOverlappedResult(pipe, &raw const ov, &raw mut transferred, true) }
                    .map_err(|e| format!("GetOverlappedResult(write): {e}"))?;
                transferred
            }
            Err(e) => return Err(format!("WriteFile: {e}")),
        };
        if n == 0 {
            return Err("WriteFile wrote 0 bytes".to_owned());
        }
        buf = &buf[n as usize..];
    }
    Ok(())
}

fn dispatch_command(
    cmd: XamlCommand,
    diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
    vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    styler: &Arc<SharedStyler>,
    dispatcher: &Arc<UiDispatcherSlot>,
) -> (XamlResponse, bool) {
    match cmd {
        XamlCommand::Ping => {
            let (node_count, mutated_count) = styler.counts();
            (
                XamlResponse::Pong {
                    node_count,
                    mutated_count,
                    layout_subscriptions: styler.layout_tracker.active_subscription_count(),
                    layout_recalc_runs: styler.layout_tracker.recalc_runs(),
                    rendering_active: styler.layout_tracker.is_rendering_active(),
                    vsync_frames_rendered: styler.layout_tracker.vsync_frames_rendered(),
                    folder_morph: styler.folder_morph.status(),
                },
                false,
            )
        }
        XamlCommand::DumpTree => {
            for _ in 0..15 {
                if styler.counts().0 > 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            (
                XamlResponse::TreeDump {
                    nodes: styler.dump_nodes(),
                },
                false,
            )
        }
        XamlCommand::InspectElement { handle } => {
            let d = Arc::clone(diag);
            let v = Arc::clone(vts);
            let s = Arc::clone(styler);
            match dispatcher.run_on_ui_thread(move || {
                let mut props = s.inspect_element(&v, handle)?;
                probe_acrylic_diagnostics(&d, handle, &mut props);
                Ok(props)
            }) {
                Ok(Ok(properties)) => (
                    XamlResponse::ElementProperties { handle, properties },
                    false,
                ),
                Ok(Err(message)) | Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::ApplyRules {
            generation,
            preset_id,
            rules,
        } => {
            styler.advance_generation(generation);
            if styler.is_stale_generation(generation) {
                return (
                    XamlResponse::ApplyResult {
                        preset_id,
                        matched_elements: 0,
                        applied_mutations: 0,
                        warnings: Vec::new(),
                        timings: ApplyTimingsUs::default(),
                    },
                    false,
                );
            }
            for _ in 0..80 {
                if styler.counts().0 > 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let d = Arc::clone(diag);
            let v = Arc::clone(vts);
            let s = Arc::clone(styler);
            let pid_clone = preset_id.clone();
            let t_enq = std::time::Instant::now();
            match dispatcher.run_on_ui_thread(move || {
                let ui_queue_us = t_enq.elapsed().as_micros() as u64;
                let (m, a, w, mut timings) = s.apply_rules(&d, &v, generation, pid_clone, rules);
                timings.ui_queue_us = ui_queue_us;
                (m, a, w, timings)
            }) {
                Ok((matched_elements, applied_mutations, warnings, timings)) => (
                    XamlResponse::ApplyResult {
                        preset_id,
                        matched_elements,
                        applied_mutations,
                        warnings,
                        timings,
                    },
                    false,
                ),
                Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::ReapplyActive => {
            let d = Arc::clone(diag);
            let v = Arc::clone(vts);
            let s = Arc::clone(styler);
            let t_enq = std::time::Instant::now();
            match dispatcher.run_on_ui_thread(move || {
                let ui_queue_us = t_enq.elapsed().as_micros() as u64;
                let t_ui = std::time::Instant::now();
                let (pid, m, a, w) = s.reapply_active(&d, &v);
                let timings = ApplyTimingsUs {
                    ui_queue_us,
                    total_ui_us: t_ui.elapsed().as_micros() as u64,
                    ..ApplyTimingsUs::default()
                };
                (pid, m, a, w, timings)
            }) {
                Ok((preset_id, matched_elements, applied_mutations, warnings, timings)) => (
                    XamlResponse::ApplyResult {
                        preset_id,
                        matched_elements,
                        applied_mutations,
                        warnings,
                        timings,
                    },
                    false,
                ),
                Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::InvokeElement { handle } => {
            let d = Arc::clone(diag);
            match dispatcher.run_on_ui_thread(move || invoke_ui_element(&d, handle)) {
                Ok(Ok(())) => (
                    XamlResponse::ApplyResult {
                        preset_id: "invoke".to_owned(),
                        matched_elements: 1,
                        applied_mutations: 1,
                        warnings: Vec::new(),
                        timings: ApplyTimingsUs::default(),
                    },
                    false,
                ),
                Ok(Err(message)) | Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::GoToVisualState {
            handle,
            state,
            use_transitions,
        } => {
            let d = Arc::clone(diag);
            match dispatcher
                .run_on_ui_thread(move || go_to_visual_state(&d, handle, &state, use_transitions))
            {
                Ok(Ok(transitioned)) => (
                    XamlResponse::ApplyResult {
                        preset_id: "go_to_state".to_owned(),
                        matched_elements: 1,
                        applied_mutations: usize::from(transitioned),
                        warnings: Vec::new(),
                        timings: ApplyTimingsUs::default(),
                    },
                    false,
                ),
                Ok(Err(message)) | Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::RecordMorphPointer { x, y } => {
            styler.folder_morph.record_pointer_position(x, y);
            let (node_count, mutated_count) = styler.counts();
            (
                XamlResponse::Pong {
                    node_count,
                    mutated_count,
                    layout_subscriptions: styler.layout_tracker.active_subscription_count(),
                    layout_recalc_runs: styler.layout_tracker.recalc_runs(),
                    rendering_active: styler.layout_tracker.is_rendering_active(),
                    vsync_frames_rendered: styler.layout_tracker.vsync_frames_rendered(),
                    folder_morph: styler.folder_morph.status(),
                },
                false,
            )
        }
        XamlCommand::ListFolderTiles => {
            let s = Arc::clone(styler);
            match dispatcher.run_on_ui_thread(move || s.folder_morph.list_folder_tiles()) {
                Ok(tiles) => (XamlResponse::FolderTiles { tiles }, false),
                Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::RevertAll => {
            let d = Arc::clone(diag);
            let v = Arc::clone(vts);
            let s = Arc::clone(styler);
            let t_enq = std::time::Instant::now();
            match dispatcher.run_on_ui_thread(move || {
                let ui_queue_us = t_enq.elapsed().as_micros() as u64;
                let (r, w, mut timings) = s.revert_all(&d, &v);
                timings.ui_queue_us = ui_queue_us;
                (r, w, timings)
            }) {
                Ok((restored_count, warnings, timings)) => (
                    XamlResponse::Reverted {
                        restored_count,
                        warnings,
                        timings,
                    },
                    false,
                ),
                Err(message) => (XamlResponse::Error { message }, false),
            }
        }
        XamlCommand::Detach => {
            let d = Arc::clone(diag);
            let v = Arc::clone(vts);
            let s = Arc::clone(styler);
            let restored_count = dispatcher
                .run_on_ui_thread(move || s.revert_all(&d, &v).0)
                .unwrap_or(0);
            (XamlResponse::Detaching { restored_count }, true)
        }
    }
}

fn teardown(
    diag: &Arc<ComPtr<IXamlDiagnosticsVtbl>>,
    vts: &Arc<ComPtr<IVisualTreeService3Vtbl>>,
    transfer: &RawSiteTransfer,
    styler: &Arc<SharedStyler>,
    dispatcher: &Arc<UiDispatcherSlot>,
    advised: bool,
) {
    let d = Arc::clone(diag);
    let v = Arc::clone(vts);
    let s = Arc::clone(styler);
    let _ = dispatcher.run_on_ui_thread(move || s.revert_all(&d, &v));
    if advised {
        // SAFETY: Unadvises visual tree notifications cleanly before releasing our callback ref.
        let _ = unsafe { (vts.vtbl().UnadviseVisualTreeChange)(vts.as_raw(), transfer.cb_raw) };
    }
    // SAFETY: Releases the COM ref added in `site_set_site` for this worker thread.
    unsafe { release_site_ref(transfer.site_raw) };
}

fn connect_pipe_with_retry(pipe_name: &str, shutdown: &AtomicBool) -> Option<HANDLE> {
    let wide = to_wide(pipe_name);
    for _ in 0..40 {
        if shutdown.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: Connects as overlapped client to host's per-user Named Pipe.
        let res = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
        };
        match res {
            Ok(h) if !h.is_invalid() && h != INVALID_HANDLE_VALUE => return Some(h),
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
                // SAFETY: Waits briefly for host pipe instance availability.
                let _ = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 100) };
            }
            _ => std::thread::sleep(Duration::from_millis(75)),
        }
    }
    None
}

fn current_exe_basename() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "unknown".to_owned())
}
