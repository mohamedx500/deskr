//! Honest process disk I/O counters via `GetProcessIoCounters`.

use deskr_platform::PlatformError;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS};

/// Snapshot of cumulative OS disk/device write operations and bytes for the current process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessIoSnapshot {
    /// Cumulative OS write I/O operations (`WriteOperationCount`).
    pub write_ops: u64,
    /// Cumulative OS write I/O bytes transferred (`WriteTransferCount`).
    pub write_bytes: u64,
}

/// Samples current-process I/O write counters via `GetCurrentProcess` and `GetProcessIoCounters`.
pub fn sample_current_process_io() -> Result<ProcessIoSnapshot, PlatformError> {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle requiring no closing.
    let proc_handle = unsafe { GetCurrentProcess() };
    let mut counters = IO_COUNTERS::default();
    // SAFETY: `proc_handle` is valid and `counters` is a writable stack `IO_COUNTERS`.
    unsafe { GetProcessIoCounters(proc_handle, &raw mut counters) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetProcessIoCounters failed: {e}")))?;
    Ok(ProcessIoSnapshot {
        write_ops: counters.WriteOperationCount,
        write_bytes: counters.WriteTransferCount,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    struct TempFileGuard(std::path::PathBuf);

    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn sample_current_process_io_detects_file_write() {
        let before = match sample_current_process_io() {
            Ok(snap) => snap,
            Err(err) => panic!("sample_current_process_io(before) failed: {err}"),
        };
        let path = std::env::temp_dir().join(format!("deskr_io_probe_{}.tmp", std::process::id()));
        let _guard = TempFileGuard(path.clone());
        let mut file = match std::fs::File::create(&path) {
            Ok(f) => f,
            Err(err) => panic!("create temp file failed: {err}"),
        };
        let payload = [0x5Au8; 4096];
        if let Err(err) = file.write_all(&payload) {
            panic!("write temp file failed: {err}");
        }
        if let Err(err) = file.sync_all() {
            panic!("sync_all temp file failed: {err}");
        }
        drop(file);

        let after = match sample_current_process_io() {
            Ok(snap) => snap,
            Err(err) => panic!("sample_current_process_io(after) failed: {err}"),
        };
        assert!(after.write_ops > before.write_ops);
        assert!(after.write_bytes >= before.write_bytes + payload.len() as u64);
    }
}
