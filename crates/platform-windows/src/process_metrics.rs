//! Honest OS process memory, CPU time, and PDH GPU utilization samplers.

use deskr_platform::{PlatformError, ProcessMetricsSnapshot};
use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME, HANDLE};
use windows::Win32::System::Performance::{
    PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_FMT_LONG, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    PSAPI_WORKING_SET_BLOCK, PSAPI_WORKING_SET_INFORMATION, QueryWorkingSet,
};
use windows::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::core::PCWSTR;

/// Samples cumulative kernel + user CPU time in 100ns units without memory/working-set queries.
pub fn sample_current_process_cpu_100ns() -> Result<u64, PlatformError> {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle requiring no closing.
    let proc_handle = unsafe { GetCurrentProcess() };
    let (kernel, user) = read_process_times(proc_handle)?;
    Ok(kernel.saturating_add(user))
}

/// Samples working set, private working set (`QueryWorkingSet`), commit, and CPU time.
pub fn sample_current_process_metrics() -> Result<ProcessMetricsSnapshot, PlatformError> {
    // SAFETY: `GetCurrentProcess` returns a pseudo-handle requiring no closing.
    let proc_handle = unsafe { GetCurrentProcess() };
    let (working_set_bytes, commit_bytes) = read_memory_counters(proc_handle)?;
    let private_working_set_bytes = read_private_working_set(proc_handle)?;
    let (kernel_time_100ns, user_time_100ns) = read_process_times(proc_handle)?;

    Ok(ProcessMetricsSnapshot {
        working_set_bytes,
        private_working_set_bytes,
        commit_bytes,
        kernel_time_100ns,
        user_time_100ns,
        gpu_util_pct: 0.0,
    })
}

fn read_memory_counters(proc_handle: HANDLE) -> Result<(u64, u64), PlatformError> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let cb = u32::try_from(std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>())
        .map_err(|e| PlatformError::OperationFailed(format!("counters size: {e}")))?;
    counters.cb = cb;
    // SAFETY: `counters` is `PROCESS_MEMORY_COUNTERS_EX` whose prefix matches `PROCESS_MEMORY_COUNTERS`.
    unsafe {
        GetProcessMemoryInfo(
            proc_handle,
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            cb,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("GetProcessMemoryInfo failed: {e}")))?;
    Ok((counters.WorkingSetSize as u64, counters.PrivateUsage as u64))
}

fn read_private_working_set(proc_handle: HANDLE) -> Result<u64, PlatformError> {
    let page_size = query_page_size();
    let mut cap_entries = 4096usize;
    loop {
        let header_bytes = std::mem::size_of::<PSAPI_WORKING_SET_INFORMATION>();
        let extra = cap_entries.saturating_mul(std::mem::size_of::<PSAPI_WORKING_SET_BLOCK>());
        let total_bytes = header_bytes + extra;
        let mut buf = vec![0usize; total_bytes.div_ceil(std::mem::size_of::<usize>())];
        let cb = u32::try_from(buf.len() * std::mem::size_of::<usize>())
            .map_err(|e| PlatformError::OperationFailed(format!("working set buf size: {e}")))?;
        // SAFETY: `buf` is `usize`-aligned and sized `cb` bytes for `PSAPI_WORKING_SET_INFORMATION`.
        let res = unsafe { QueryWorkingSet(proc_handle, buf.as_mut_ptr().cast(), cb) };
        let entries = buf.first().copied().unwrap_or(0);
        if res.is_ok() {
            return Ok(count_private_pages(&buf, entries) * page_size);
        }
        if entries + 256 > cap_entries {
            cap_entries = entries + 1024;
        } else {
            return Err(PlatformError::OperationFailed(
                "QueryWorkingSet failed".into(),
            ));
        }
    }
}

fn count_private_pages(buf: &[usize], entries: usize) -> u64 {
    let available = buf.len().saturating_sub(1).min(entries);
    let mut private_pages = 0u64;
    for &raw_block in &buf[1..1 + available] {
        // Bit 8 (0x100) in `PSAPI_WORKING_SET_BLOCK.Flags` marks shared pages.
        if (raw_block & 0x100) == 0 {
            private_pages += 1;
        }
    }
    private_pages
}

fn query_page_size() -> u64 {
    let mut info = SYSTEM_INFO::default();
    // SAFETY: `info` is a valid writable `SYSTEM_INFO` struct.
    unsafe { GetSystemInfo(&raw mut info) };
    u64::from(info.dwPageSize.max(4096))
}

fn read_process_times(proc_handle: HANDLE) -> Result<(u64, u64), PlatformError> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: All four `FILETIME` pointers reference valid writable stack locals.
    unsafe {
        GetProcessTimes(
            proc_handle,
            &raw mut creation,
            &raw mut exit,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("GetProcessTimes failed: {e}")))?;
    Ok((filetime_to_u64(kernel), filetime_to_u64(user)))
}

const fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// PDH `\GPU Engine(pid_<pid>_*)\Utilization Percentage` sampler for a target process.
pub struct GpuEngineMonitor {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl GpuEngineMonitor {
    /// Opens a PDH query monitoring GPU engine utilization for `pid`.
    pub fn for_pid(pid: u32) -> Result<Self, PlatformError> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: `query` receives the opened PDH query handle.
        let open_rc = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) };
        if open_rc != ERROR_SUCCESS.0 {
            return Err(PlatformError::OperationFailed(format!(
                "PdhOpenQueryW failed: {open_rc:#x}"
            )));
        }
        let path_w: Vec<u16> = format!("\\GPU Engine(pid_{pid}_*)\\Utilization Percentage\0")
            .encode_utf16()
            .collect();
        let mut counter = PDH_HCOUNTER::default();
        let path_ptr = PCWSTR(path_w.as_ptr());
        // SAFETY: `query` is open and `path_ptr` points to null-terminated UTF-16.
        let add_rc = unsafe { PdhAddEnglishCounterW(query, path_ptr, 0, &raw mut counter) };
        if add_rc != ERROR_SUCCESS.0 {
            // SAFETY: Close query handle on counter setup failure.
            let _ = unsafe { PdhCloseQuery(query) };
            return Err(PlatformError::OperationFailed(format!(
                "PdhAddEnglishCounterW failed: {add_rc:#x}"
            )));
        }
        // SAFETY: Initial baseline sample required by rate-based PDH counters.
        let _ = unsafe { PdhCollectQueryData(query) };
        Ok(Self { query, counter })
    }

    /// Collects and sums GPU engine utilization percentage across active engines for the PID.
    pub fn sample_pct(&mut self) -> f64 {
        // SAFETY: `self.query` is an open PDH query handle.
        if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS.0 {
            return 0.0;
        }
        let mut buf_size = 0u32;
        let mut item_count = 0u32;
        // SAFETY: First call queries required byte size for `PDH_FMT_COUNTERVALUE_ITEM_W` array.
        let probe_rc = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &raw mut buf_size,
                &raw mut item_count,
                None,
            )
        };
        if probe_rc != PDH_MORE_DATA || buf_size == 0 {
            return 0.0;
        }
        let elem_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let len = (buf_size as usize).div_ceil(elem_size);
        let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); len];
        // SAFETY: `items` provides at least `buf_size` writable bytes for PDH formatted array.
        let read_rc = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &raw mut buf_size,
                &raw mut item_count,
                Some(items.as_mut_ptr()),
            )
        };
        if read_rc != ERROR_SUCCESS.0 {
            return 0.0;
        }
        let valid = (item_count as usize).min(items.len());
        items[..valid]
            .iter()
            // SAFETY: `Anonymous.doubleValue` is active because `PDH_FMT_DOUBLE` was requested.
            .map(|item| unsafe { item.FmtValue.Anonymous.doubleValue }.max(0.0))
            .sum()
    }
}

impl Drop for GpuEngineMonitor {
    fn drop(&mut self) {
        // SAFETY: `self.query` is owned by `GpuEngineMonitor` and closed once here.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}

/// PDH `\Thread(<stem>*/*)\Context Switches/sec` monitor filtered to a target thread ID.
pub struct ThreadWakeupMonitor {
    query: PDH_HQUERY,
    id_counter: PDH_HCOUNTER,
    csw_counter: PDH_HCOUNTER,
    target_tid: u32,
}

impl ThreadWakeupMonitor {
    /// Opens a PDH query tracking context switches/sec for `target_tid` under executable `stem`.
    pub fn for_thread(stem: &str, target_tid: u32) -> Result<Self, PlatformError> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: `query` receives the opened PDH query handle.
        let open_rc = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) };
        if open_rc != ERROR_SUCCESS.0 {
            return Err(PlatformError::OperationFailed(format!(
                "PdhOpenQueryW failed: {open_rc:#x}"
            )));
        }
        let id_path = utf16_z(&format!("\\Thread({stem}/*)\\ID Thread"));
        let csw_path = utf16_z(&format!("\\Thread({stem}/*)\\Context Switches/sec"));
        let mut id_counter = PDH_HCOUNTER::default();
        let mut csw_counter = PDH_HCOUNTER::default();
        // SAFETY: `query` is open and counter paths are null-terminated UTF-16 strings.
        let rc1 = unsafe {
            PdhAddEnglishCounterW(query, PCWSTR(id_path.as_ptr()), 0, &raw mut id_counter)
        };
        // SAFETY: `query` is open and counter path is null-terminated UTF-16.
        let rc2 = unsafe {
            PdhAddEnglishCounterW(query, PCWSTR(csw_path.as_ptr()), 0, &raw mut csw_counter)
        };
        if rc1 != ERROR_SUCCESS.0 || rc2 != ERROR_SUCCESS.0 {
            // SAFETY: Close query handle on setup failure.
            let _ = unsafe { PdhCloseQuery(query) };
            return Err(PlatformError::OperationFailed(format!(
                "PdhAddEnglishCounterW(Thread) failed: id={rc1:#x}, csw={rc2:#x}"
            )));
        }
        // SAFETY: Initial baseline sample required by rate-based PDH counters.
        let _ = unsafe { PdhCollectQueryData(query) };
        Ok(Self {
            query,
            id_counter,
            csw_counter,
            target_tid,
        })
    }

    /// Collects context switches/sec (`wakeups/s`) for the tracked thread ID.
    pub fn sample_wakeups_per_sec(&mut self) -> f64 {
        // SAFETY: `self.query` is an open PDH query handle.
        if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS.0 {
            return 0.0;
        }
        let ids = read_pdh_array(self.id_counter, PDH_FMT_LONG);
        let Some((target_idx, target_name)) = ids.iter().enumerate().find_map(|(idx, item)| {
            // SAFETY: `longValue` is active because `PDH_FMT_LONG` was requested.
            let tid = unsafe { item.FmtValue.Anonymous.longValue };
            (tid as u32 == self.target_tid).then(|| (idx, unsafe_pwstr_to_string(item.szName)))
        }) else {
            return 0.0;
        };
        let occ = ids[..target_idx]
            .iter()
            .filter(|item| unsafe_pwstr_to_string(item.szName) == target_name)
            .count();
        let csws = read_pdh_array(self.csw_counter, PDH_FMT_DOUBLE);
        csws.iter()
            .filter(|item| unsafe_pwstr_to_string(item.szName) == target_name)
            .nth(occ)
            .map_or(0.0, |item| {
                // SAFETY: `doubleValue` is active because `PDH_FMT_DOUBLE` was requested.
                unsafe { item.FmtValue.Anonymous.doubleValue }.max(0.0)
            })
    }
}

impl Drop for ThreadWakeupMonitor {
    fn drop(&mut self) {
        // SAFETY: `self.query` is owned by `ThreadWakeupMonitor` and closed once here.
        let _ = unsafe { PdhCloseQuery(self.query) };
    }
}

fn utf16_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn read_pdh_array(counter: PDH_HCOUNTER, fmt: PDH_FMT) -> Vec<PDH_FMT_COUNTERVALUE_ITEM_W> {
    let mut buf_size = 0u32;
    let mut item_count = 0u32;
    // SAFETY: Queries required buffer size for `PDH_FMT_COUNTERVALUE_ITEM_W` array.
    let probe_rc = unsafe {
        PdhGetFormattedCounterArrayW(counter, fmt, &raw mut buf_size, &raw mut item_count, None)
    };
    if probe_rc != PDH_MORE_DATA || buf_size == 0 {
        return Vec::new();
    }
    let elem_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let len = (buf_size as usize).div_ceil(elem_size);
    let mut items = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); len];
    // SAFETY: `items` provides at least `buf_size` writable bytes.
    let rc = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            fmt,
            &raw mut buf_size,
            &raw mut item_count,
            Some(items.as_mut_ptr()),
        )
    };
    if rc != ERROR_SUCCESS.0 {
        return Vec::new();
    }
    items.truncate((item_count as usize).min(items.len()));
    items
}

fn unsafe_pwstr_to_string(ptr: windows::core::PWSTR) -> String {
    if ptr.0.is_null() {
        return String::new();
    }
    // SAFETY: PDH returns null-terminated UTF-16 instance names valid until the next collect.
    unsafe { ptr.to_string() }.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_current_process_memory_and_gpu_monitor() {
        let snap = match sample_current_process_metrics() {
            Ok(s) => s,
            Err(err) => panic!("sample_current_process_metrics failed: {err}"),
        };
        assert!(snap.working_set_bytes > 0);
        assert!(snap.private_working_set_bytes > 0);
        assert!(snap.private_working_set_bytes <= snap.working_set_bytes);
        assert!(snap.commit_bytes > 0);

        if let Ok(mut mon) = GpuEngineMonitor::for_pid(std::process::id()) {
            let pct = mon.sample_pct();
            assert!(pct >= 0.0);
        }
    }
}
