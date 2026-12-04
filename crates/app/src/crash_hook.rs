//! Storage path resolution, rotating file logging, and bounded PII-scrubbed panic hook.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use deskr_core::config::LoggingConfig;
use deskr_core::{StoragePaths, sanitize_pii};
use deskr_features::logging::{LogLevelHandle, RotatingFileSubscriber};

const MAX_PANIC_FILES: usize = 5;
const MAX_PANIC_BYTES: usize = 64 * 1024;
const LAST_HOST_ERROR_FILE: &str = "last_host_error.txt";

/// Persists a concise PII-scrubbed host startup/runtime error for Diagnostics even when offline.
pub fn record_last_host_error(logs_dir: &Path, message: &str) {
    let _ = fs::create_dir_all(logs_dir);
    let user_profile = std::env::var("USERPROFILE").ok();
    let username = std::env::var("USERNAME").ok();
    let local_app_data = std::env::var("LOCALAPPDATA").ok();
    let mut clean = sanitize_pii(
        message.trim(),
        user_profile.as_deref(),
        username.as_deref(),
        local_app_data.as_deref(),
    );
    if clean.len() > 2048 {
        clean.truncate(2048);
    }
    if !clean.is_empty() {
        let _ = fs::write(logs_dir.join(LAST_HOST_ERROR_FILE), clean);
    }
}

/// Clears any stale persisted host startup/runtime error once `--host` starts cleanly.
pub fn clear_last_host_error(logs_dir: &Path) {
    let _ = fs::remove_file(logs_dir.join(LAST_HOST_ERROR_FILE));
}

/// Resolves canonical [`StoragePaths`] honoring `DESKR_DATA_DIR`, `portable.flag`, and env overrides.
#[must_use]
pub fn resolve_storage_paths() -> StoragePaths {
    let mut paths = if let Ok(data_dir) = std::env::var("DESKR_DATA_DIR")
        && !data_dir.trim().is_empty()
    {
        StoragePaths::from_root(PathBuf::from(data_dir), true)
    } else {
        let exe_path = std::env::current_exe().ok();
        let exe_dir = exe_path.as_deref().and_then(Path::parent);
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        StoragePaths::resolve(exe_dir, local_app_data.as_deref())
    };
    if let Ok(j) = std::env::var("DESKR_JOURNAL_PATH")
        && !j.trim().is_empty()
    {
        paths.journal_json = PathBuf::from(j);
    }
    if let Ok(c) = std::env::var("DESKR_CRASH_HISTORY_PATH")
        && !c.trim().is_empty()
    {
        paths.crash_history_json = PathBuf::from(c);
    }
    paths
}

/// Initializes the rotating local log subscriber using `cfg` inside `paths.logs_dir`.
pub fn init_logging(paths: &StoragePaths, cfg: &LoggingConfig) -> Option<LogLevelHandle> {
    let sub = RotatingFileSubscriber::new(paths.logs_dir.clone(), cfg);
    let handle = sub.level_handle();
    if tracing::subscriber::set_global_default(sub).is_ok() {
        Some(handle)
    } else {
        None
    }
}

/// Installs the bounded PII-scrubbed panic hook writing local summaries inside `logs_dir`.
pub fn install_panic_hook(logs_dir: &Path) {
    let dir = logs_dir.to_path_buf();
    let user_profile = std::env::var("USERPROFILE").ok();
    let username = std::env::var("USERNAME").ok();
    let local_app_data = std::env::var("LOCALAPPDATA").ok();

    std::panic::set_hook(Box::new(move |info| {
        let _ = fs::create_dir_all(&dir);
        prune_old_panics(&dir, MAX_PANIC_FILES.saturating_sub(1));
        let epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let pid = std::process::id();
        let path = dir.join(format!("panic-{epoch:012}-{pid}.txt"));

        let location = info.location().map_or_else(
            || "unknown".to_owned(),
            |l| format!("{}:{}", l.file(), l.line()),
        );
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| info.payload().downcast_ref::<String>().map(String::as_str))
            .unwrap_or("non-string panic payload");
        let raw = format!("deskr panic at {location}\nmessage: {msg}\n");
        let mut clean = sanitize_pii(
            &raw,
            user_profile.as_deref(),
            username.as_deref(),
            local_app_data.as_deref(),
        );
        if clean.len() > MAX_PANIC_BYTES {
            clean.truncate(MAX_PANIC_BYTES);
        }
        let _ = fs::write(&path, &clean);
        let _ = fs::write(dir.join(LAST_HOST_ERROR_FILE), clean);
        eprintln!("deskr panic recorded locally");
    }));
}

fn prune_old_panics(logs_dir: &Path, max_files: usize) {
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return;
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("panic-") && name.ends_with(".txt") {
                Some((name, e.path()))
            } else {
                None
            }
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let remove_count = files.len().saturating_sub(max_files);
    for (_, p) in files.into_iter().take(remove_count) {
        let _ = fs::remove_file(p);
    }
}
