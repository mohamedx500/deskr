//! Zero-idle-CPU overlapped `ReadDirectoryChangesW` directory watcher for Windows.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};

use deskr_platform::{
    DirectoryWatchHandle, FileWatcher, PlatformError, WatchConfig, WatchEvent, WatchEventSink,
};
use windows::Win32::Foundation::{
    ERROR_IO_PENDING, ERROR_NOTIFY_ENUM_DIR, ERROR_OPERATION_ABORTED, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};
use windows::core::PCWSTR;

use crate::notify_parse::parse_notify_records;
use crate::win32_raii::{OwnedEvent, OwnedHandle};

const DEFAULT_BUFFER_BYTES: usize = 64 * 1024;
const MIN_BUFFER_BYTES: usize = 512;

/// Overlapped `ReadDirectoryChangesW` [`FileWatcher`] implementation (`0.0%` idle CPU).
#[derive(Debug, Clone, Copy)]
pub struct WindowsFileWatcher {
    buffer_bytes: usize,
}

impl Default for WindowsFileWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsFileWatcher {
    /// Creates a watcher using a 64 KiB `DWORD`-aligned notification buffer.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buffer_bytes: DEFAULT_BUFFER_BYTES,
        }
    }

    /// Creates a watcher with a custom buffer size (clamped to `>= 512` bytes for overflow tests).
    #[must_use]
    pub fn with_buffer_bytes(buffer_bytes: usize) -> Self {
        Self {
            buffer_bytes: buffer_bytes.max(MIN_BUFFER_BYTES),
        }
    }

    pub(crate) fn watch_with_handle(
        &self,
        config: WatchConfig,
        sink: Box<dyn WatchEventSink>,
    ) -> Result<WindowsDirectoryWatchHandle, PlatformError> {
        let dir_handle = open_watched_directory(&config.root)?;
        let io_event = OwnedEvent::new_manual_reset(false)?;
        let stop_event = Arc::new(OwnedEvent::new_manual_reset(false)?);
        let stop_flag = Arc::new(AtomicBool::new(false));
        let wakeups = Arc::new(AtomicU64::new(0));

        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), PlatformError>>(1);
        let ctx = WatcherThreadCtx {
            root: config.root.clone(),
            recursive: config.recursive,
            dir_handle,
            io_event,
            stop_event: Arc::clone(&stop_event),
            stop_flag: Arc::clone(&stop_flag),
            wakeups: Arc::clone(&wakeups),
            buffer_words: self.buffer_bytes.div_ceil(4).max(128),
            sink,
        };

        let thread = thread::Builder::new()
            .name("deskr-fs-watch".to_owned())
            .spawn(move || run_watch_loop(ctx, ready_tx))
            .map_err(|e| PlatformError::OperationFailed(format!("spawn watcher thread: {e}")))?;

        match ready_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                let _ = thread.join();
                return Err(err);
            }
            Err(_) => {
                let _ = thread.join();
                return Err(PlatformError::OperationFailed(
                    "watcher thread exited during startup".into(),
                ));
            }
        }

        Ok(WindowsDirectoryWatchHandle {
            root: config.root,
            recursive: config.recursive,
            stop_flag,
            stop_event,
            wakeups,
            thread: Some(thread),
        })
    }
}

/// Active Windows directory watch handle stopped cleanly via [`Self::stop`] or [`Drop`].
pub struct WindowsDirectoryWatchHandle {
    root: PathBuf,
    recursive: bool,
    stop_flag: Arc<AtomicBool>,
    stop_event: Arc<OwnedEvent>,
    wakeups: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl WindowsDirectoryWatchHandle {
    /// Returns the count of I/O wakeups observed on the background watcher thread.
    #[must_use]
    pub fn io_wakeup_count(&self) -> u64 {
        self.wakeups.load(Ordering::SeqCst)
    }

    fn shutdown(&mut self) -> Result<(), PlatformError> {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.stop_event.set()?;
        if let Some(handle) = self.thread.take() {
            handle
                .join()
                .map_err(|_| PlatformError::OperationFailed("watcher thread panicked".into()))?;
        }
        Ok(())
    }
}

impl DirectoryWatchHandle for WindowsDirectoryWatchHandle {
    fn root(&self) -> &Path {
        &self.root
    }

    fn is_recursive(&self) -> bool {
        self.recursive
    }

    fn stop(mut self: Box<Self>) -> Result<(), PlatformError> {
        self.shutdown()
    }
}

impl Drop for WindowsDirectoryWatchHandle {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

impl FileWatcher for WindowsFileWatcher {
    fn watch(
        &self,
        config: WatchConfig,
        sink: Box<dyn WatchEventSink>,
    ) -> Result<Box<dyn DirectoryWatchHandle>, PlatformError> {
        Ok(Box::new(self.watch_with_handle(config, sink)?))
    }
}

struct WatcherThreadCtx {
    root: PathBuf,
    recursive: bool,
    dir_handle: OwnedHandle,
    io_event: OwnedEvent,
    stop_event: Arc<OwnedEvent>,
    stop_flag: Arc<AtomicBool>,
    wakeups: Arc<AtomicU64>,
    buffer_words: usize,
    sink: Box<dyn WatchEventSink>,
}

fn open_watched_directory(root: &Path) -> Result<OwnedHandle, PlatformError> {
    if !root.is_dir() {
        return Err(PlatformError::OperationFailed(format!(
            "watch root is not an existing directory: {}",
            root.display()
        )));
    }
    let wide: Vec<u16> = root
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is null-terminated UTF-16; sharing allows concurrent renames/deletes.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("CreateFileW({}): {e}", root.display())))?;
    Ok(OwnedHandle(handle))
}

fn run_watch_loop(
    mut ctx: WatcherThreadCtx,
    ready_tx: std::sync::mpsc::SyncSender<Result<(), PlatformError>>,
) {
    let mut buffer = vec![0u32; ctx.buffer_words];
    let mut pending_rename_old: Option<PathBuf> = None;
    let mut ready_tx = Some(ready_tx);
    let mut sync_overflow_retries = 0u32;
    let notify_filter = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_ATTRIBUTES
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_CREATION;

    while !ctx.stop_flag.load(Ordering::SeqCst)
        && step_watch_once(
            &mut ctx,
            &mut buffer,
            notify_filter,
            &mut pending_rename_old,
            &mut ready_tx,
            &mut sync_overflow_retries,
        )
    {}

    if let Some(old_path) = pending_rename_old.take() {
        ctx.sink.on_events(vec![WatchEvent::Removed(old_path)]);
    }
}

fn step_watch_once(
    ctx: &mut WatcherThreadCtx,
    buffer: &mut [u32],
    notify_filter: windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE,
    pending_rename_old: &mut Option<PathBuf>,
    ready_tx: &mut Option<std::sync::mpsc::SyncSender<Result<(), PlatformError>>>,
    sync_overflow_retries: &mut u32,
) -> bool {
    const MAX_SYNC_OVERFLOW_RETRIES: u32 = 16;
    if let Err(err) = ctx.io_event.reset() {
        send_ready_err(ready_tx, err);
        return false;
    }
    let mut overlapped = OVERLAPPED {
        hEvent: ctx.io_event.raw(),
        ..Default::default()
    };
    match issue_read_changes(
        ctx,
        buffer,
        notify_filter,
        &mut overlapped,
        pending_rename_old,
    ) {
        ArmResult::Armed => *sync_overflow_retries = 0,
        ArmResult::OverflowRetry if *sync_overflow_retries < MAX_SYNC_OVERFLOW_RETRIES => {
            *sync_overflow_retries += 1;
            return true;
        }
        ArmResult::OverflowRetry | ArmResult::Failed => {
            send_ready_err(
                ready_tx,
                PlatformError::OperationFailed("ReadDirectoryChangesW failed to arm watch".into()),
            );
            return false;
        }
    }
    if let Some(tx) = ready_tx.take() {
        let _ = tx.send(Ok(()));
    }
    let handles = [ctx.io_event.raw(), ctx.stop_event.raw()];
    // SAFETY: Both `io_event` and `stop_event` are valid Win32 event handles alive past this wait.
    let wait = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
    if wait != WAIT_OBJECT_0 {
        cancel_and_drain_overlapped(ctx.dir_handle.0, &overlapped);
        return false;
    }
    ctx.wakeups.fetch_add(1, Ordering::SeqCst);
    handle_completed_io(ctx, buffer, &overlapped, pending_rename_old)
}

fn send_ready_err(
    ready_tx: &mut Option<std::sync::mpsc::SyncSender<Result<(), PlatformError>>>,
    err: PlatformError,
) {
    if let Some(tx) = ready_tx.take() {
        let _ = tx.send(Err(err));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArmResult {
    Armed,
    OverflowRetry,
    Failed,
}

pub(crate) fn classify_read_changes_result(res: &windows::core::Result<()>) -> ArmResult {
    match res {
        Ok(()) => ArmResult::Armed,
        Err(err) if err.code() == ERROR_IO_PENDING.to_hresult() => ArmResult::Armed,
        Err(err) if err.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => ArmResult::OverflowRetry,
        Err(_) => ArmResult::Failed,
    }
}

fn issue_read_changes(
    ctx: &mut WatcherThreadCtx,
    buffer: &mut [u32],
    notify_filter: windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE,
    overlapped: &mut OVERLAPPED,
    pending_rename_old: &mut Option<PathBuf>,
) -> ArmResult {
    let byte_cap = u32::try_from(std::mem::size_of_val(buffer)).unwrap_or(u32::MAX);
    // SAFETY: `dir_handle` is opened with `FILE_FLAG_OVERLAPPED`, `buffer` is `DWORD`-aligned and stays pinned until `GetOverlappedResult` completes or `CancelIoEx` drains it.
    let res = unsafe {
        ReadDirectoryChangesW(
            ctx.dir_handle.0,
            buffer.as_mut_ptr().cast(),
            byte_cap,
            ctx.recursive,
            notify_filter,
            None,
            Some(overlapped),
            None,
        )
    };
    let outcome = classify_read_changes_result(&res);
    if outcome != ArmResult::Armed {
        *pending_rename_old = None;
        ctx.sink.on_events(vec![WatchEvent::OverflowRescanRequired]);
    }
    outcome
}

fn cancel_and_drain_overlapped(dir_handle: HANDLE, overlapped: &OVERLAPPED) {
    // SAFETY: `dir_handle` is valid and `overlapped` remains alive until `GetOverlappedResult` returns.
    let _ = unsafe { CancelIoEx(dir_handle, Some(overlapped)) };
    let mut transferred = 0u32;
    // SAFETY: Waiting for cancellation completion ensures the kernel no longer writes to `overlapped` or `buffer`.
    let _ = unsafe { GetOverlappedResult(dir_handle, overlapped, &mut transferred, true) };
}

fn handle_completed_io(
    ctx: &mut WatcherThreadCtx,
    buffer: &[u32],
    overlapped: &OVERLAPPED,
    pending_rename_old: &mut Option<PathBuf>,
) -> bool {
    let mut bytes = 0u32;
    // SAFETY: `io_event` has signaled so `GetOverlappedResult(..., false)` retrieves the completed I/O status.
    let res = unsafe { GetOverlappedResult(ctx.dir_handle.0, overlapped, &mut bytes, false) };
    match res {
        Ok(()) => {
            if bytes == 0 {
                *pending_rename_old = None;
                ctx.sink.on_events(vec![WatchEvent::OverflowRescanRequired]);
                return true;
            }
            let events = parse_notify_records(&ctx.root, buffer, bytes, pending_rename_old);
            if !events.is_empty() {
                ctx.sink.on_events(events);
            }
            true
        }
        Err(err) if err.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => {
            *pending_rename_old = None;
            ctx.sink.on_events(vec![WatchEvent::OverflowRescanRequired]);
            true
        }
        Err(err) if err.code() == ERROR_OPERATION_ABORTED.to_hresult() => false,
        Err(_) => {
            *pending_rename_old = None;
            ctx.sink.on_events(vec![WatchEvent::OverflowRescanRequired]);
            false
        }
    }
}

#[cfg(test)]
#[path = "file_watcher_tests.rs"]
mod tests;
