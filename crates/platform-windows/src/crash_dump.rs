//! Unhandled exception `MiniDumpNormal` writer (max 3 local `.dmp` files, zero telemetry).

use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{FreeLibrary, HANDLE, HMODULE};
use windows::Win32::Storage::FileSystem::{
    CREATE_ALWAYS, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_POINTERS, MiniDumpNormal, SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
use windows::core::{PCWSTR, s, w};

use crate::win32_raii::OwnedHandle;

const EXCEPTION_CONTINUE_SEARCH_VAL: i32 = 0;
const MAX_MINIDUMP_FILES: usize = 3;

static DUMP_DIR: OnceLock<PathBuf> = OnceLock::new();

#[repr(C)]
struct MinidumpExceptionInformation {
    thread_id: u32,
    exception_pointers: *mut EXCEPTION_POINTERS,
    client_pointers: i32,
}

// SAFETY: Function pointer ABI matching `dbghelp.dll::MiniDumpWriteDump`.
type MiniDumpWriteDumpFn = unsafe extern "system" fn(
    hprocess: HANDLE,
    processid: u32,
    hfile: HANDLE,
    dumptype: i32,
    exceptionparam: *const MinidumpExceptionInformation,
    userstreamparam: *const c_void,
    callbackparam: *const c_void,
) -> i32;

/// Registers the local-only `MiniDumpNormal` unhandled exception filter targeting `logs_dir`.
pub fn install_minidump_handler(logs_dir: &Path) {
    let _ = fs::create_dir_all(logs_dir);
    let _ = DUMP_DIR.set(logs_dir.to_path_buf());
    // SAFETY: Registers a process-wide unhandled exception filter returning `EXCEPTION_CONTINUE_SEARCH`.
    let _ = unsafe { SetUnhandledExceptionFilter(Some(unhandled_exception_filter)) };
}

/// Prunes old `minidump-*.dmp` files in `logs_dir`, keeping at most `max_files` dumps.
pub fn prune_old_dumps(logs_dir: &Path, max_files: usize) {
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return;
    };
    let mut dumps: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("minidump-") && name.ends_with(".dmp") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    if dumps.len() <= max_files {
        return;
    }
    dumps.sort_by(|a, b| a.0.cmp(&b.0));
    let remove_count = dumps.len().saturating_sub(max_files);
    for (_, path) in dumps.into_iter().take(remove_count) {
        let _ = fs::remove_file(path);
    }
}

/// Counts retained `.dmp` and `panic-*.txt` crash files inside `logs_dir`.
#[must_use]
pub fn count_local_dump_files(logs_dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            (name.starts_with("minidump-") && name.ends_with(".dmp"))
                || (name.starts_with("panic-") && name.ends_with(".txt"))
        })
        .count()
}

// SAFETY: Invoked by Windows SEH on unhandled exceptions.
unsafe extern "system" fn unhandled_exception_filter(
    exception_info: *const EXCEPTION_POINTERS,
) -> i32 {
    if let Some(dir) = DUMP_DIR.get() {
        let _ = fs::create_dir_all(dir);
        prune_old_dumps(dir, MAX_MINIDUMP_FILES.saturating_sub(1));
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let pid = std::process::id();
        let path = dir.join(format!("minidump-{epoch:012}-{pid}.dmp"));
        write_minidump_normal(&path, exception_info);
    }
    EXCEPTION_CONTINUE_SEARCH_VAL
}

fn write_minidump_normal(path: &Path, exception_info: *const EXCEPTION_POINTERS) {
    // SAFETY: Dynamically loads `dbghelp.dll` if present; gracefully skips if missing.
    let Ok(module): Result<HMODULE, _> = (unsafe { LoadLibraryW(w!("dbghelp.dll")) }) else {
        return;
    };
    if let Some(write_dump) = resolve_minidump_fn(module)
        && let Some(file_handle) = open_dump_file(path)
    {
        let _file_guard = OwnedHandle(file_handle);
        let exc = MinidumpExceptionInformation {
            thread_id: 0,
            exception_pointers: exception_info.cast_mut(),
            client_pointers: 0,
        };
        let exc_ptr = if exception_info.is_null() {
            std::ptr::null()
        } else {
            &raw const exc
        };
        // SAFETY: `MiniDumpNormal` writes minimal thread/stack context only (never full heap).
        let _ = unsafe {
            write_dump(
                GetCurrentProcess(),
                GetCurrentProcessId(),
                file_handle,
                MiniDumpNormal.0,
                exc_ptr,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
    }
    // SAFETY: Balances `LoadLibraryW` above.
    let _ = unsafe { FreeLibrary(module) };
}

fn resolve_minidump_fn(module: HMODULE) -> Option<MiniDumpWriteDumpFn> {
    // SAFETY: Raw `FARPROC` signature returned by `GetProcAddress`.
    type RawProc = unsafe extern "system" fn() -> isize;
    // SAFETY: Resolves `MiniDumpWriteDump` symbol from `dbghelp.dll`.
    let proc = unsafe { GetProcAddress(module, s!("MiniDumpWriteDump")) }?;
    // SAFETY: `MiniDumpWriteDump` matches `MiniDumpWriteDumpFn` ABI in `dbghelp.dll`.
    let fun = unsafe { std::mem::transmute::<RawProc, MiniDumpWriteDumpFn>(proc) };
    Some(fun)
}

fn open_dump_file(path: &Path) -> Option<HANDLE> {
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated UTF-16 creating the `.dmp` file locally.
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()
}
