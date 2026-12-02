//! Spawning and clean-shutdown coordination for the `--guard` watchdog child process.

use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::HostError;
use deskr_platform::PlatformError;

/// Parameters passed when `--host` spawns its companion `--guard` watchdog process.
#[derive(Debug, Clone)]
pub struct GuardSpawnSpec<'a> {
    /// Path to `deskr.exe`.
    pub exe_path: &'a Path,
    /// Current `--host` OS PID.
    pub host_pid: u32,
    /// Optional `--host` session identifier for journal replay fencing.
    pub session_id: Option<u64>,
    /// Path to `journal.json`.
    pub journal_path: &'a Path,
    /// Path to `crash_history.json`.
    pub crash_history_path: &'a Path,
    /// Name of the clean-shutdown Win32 event (`Local\deskr-guard-clean-<sid>-<pid>`).
    pub clean_event_name: &'a str,
}

/// Builds the CLI argument vector for spawning `--guard`.
#[must_use]
pub fn build_guard_args(spec: &GuardSpawnSpec<'_>) -> Vec<String> {
    let mut args = vec![
        "--guard".to_owned(),
        "--pid".to_owned(),
        spec.host_pid.to_string(),
        "--journal".to_owned(),
        spec.journal_path.to_string_lossy().to_string(),
        "--clean-event".to_owned(),
        spec.clean_event_name.to_owned(),
        "--crash-history".to_owned(),
        spec.crash_history_path.to_string_lossy().to_string(),
    ];
    if let Some(sid) = spec.session_id {
        args.push("--session".to_owned());
        args.push(sid.to_string());
    }
    args
}

/// Spawns `--guard` as a detached headless child process.
pub fn spawn_guard_std(spec: &GuardSpawnSpec<'_>) -> Result<Child, HostError> {
    let args = build_guard_args(spec);
    Command::new(spec.exe_path)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            HostError::Platform(PlatformError::OperationFailed(format!(
                "failed to spawn --guard: {e}"
            )))
        })
}
