//! Win32 OS clipboard UTF-16 text setter for diagnostic reports.

use deskr_platform::{Clipboard, PlatformError};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

const CF_UNICODETEXT_FMT: u32 = 13;

/// Win32 [`Clipboard`] implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsClipboard;

struct ClipboardSession;

impl ClipboardSession {
    fn open() -> Result<Self, PlatformError> {
        // SAFETY: `OpenClipboard(None)` locks the clipboard for the current task until `CloseClipboard`.
        unsafe { OpenClipboard(None) }
            .map_err(|e| PlatformError::OperationFailed(format!("OpenClipboard failed: {e}")))?;
        Ok(Self)
    }
}

impl Drop for ClipboardSession {
    fn drop(&mut self) {
        // SAFETY: Balances successful `OpenClipboard(None)` on this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

impl Clipboard for WindowsClipboard {
    fn set_text(&self, text: &str) -> Result<(), PlatformError> {
        let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let byte_len = utf16.len().saturating_mul(std::mem::size_of::<u16>());

        let _session = ClipboardSession::open()?;
        // SAFETY: Clipboard is open on this thread; empties prior clipboard ownership.
        unsafe { EmptyClipboard() }
            .map_err(|e| PlatformError::OperationFailed(format!("EmptyClipboard failed: {e}")))?;

        // SAFETY: Allocates moveable global memory sized for UTF-16 buffer + NUL terminator.
        let hmem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }
            .map_err(|e| PlatformError::OperationFailed(format!("GlobalAlloc failed: {e}")))?;
        // SAFETY: `hmem` is newly allocated and valid until locked/freed.
        let ptr = unsafe { GlobalLock(hmem) } as *mut u16;
        if ptr.is_null() {
            // SAFETY: `hmem` failed to lock and is freed before returning error.
            let _ = unsafe { GlobalFree(Some(hmem)) };
            return Err(PlatformError::OperationFailed(
                "GlobalLock returned null".into(),
            ));
        }
        // SAFETY: `ptr` points to `utf16.len()` writable `u16` elements allocated above.
        unsafe { std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len()) };
        // SAFETY: Unlocks `hmem` before transferring ownership to `SetClipboardData`.
        let _ = unsafe { GlobalUnlock(hmem) };

        // SAFETY: On success, Windows owns `hmem`; on failure, we free `hmem` below.
        if let Err(err) = unsafe { SetClipboardData(CF_UNICODETEXT_FMT, Some(HANDLE(hmem.0))) } {
            // SAFETY: `SetClipboardData` failed, so caller retains ownership and frees `hmem`.
            let _ = unsafe { GlobalFree(Some(hmem)) };
            return Err(PlatformError::OperationFailed(format!(
                "SetClipboardData(CF_UNICODETEXT) failed: {err}"
            )));
        }
        Ok(())
    }
}
