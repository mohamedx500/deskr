//! Persistent crash-timestamp ring buffer for 3-crashes-in-5-min Safe Mode gating.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::journal::{ensure_parent_dir, quarantine_corrupt_file, write_atomic_bytes};

/// Maximum crash timestamps retained in [`CrashHistory::recent_crashes_epoch_secs`].
pub const MAX_CRASH_RECORDS: usize = 16;

/// Persistent ring buffer tracking recent unclean `--host` exits for Safe Mode detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashHistory {
    /// Schema version (`1`).
    pub schema_version: u32,
    /// Recent crash timestamps (Unix epoch seconds, bounded to [`MAX_CRASH_RECORDS`]).
    pub recent_crashes_epoch_secs: Vec<u64>,
    /// Last session ID recorded to prevent double-counting between `--guard` and `startup_self_heal`.
    pub last_recorded_session_id: Option<u64>,
    /// Whether Safe Mode is currently engaged.
    pub safe_mode_active: bool,
    /// Optional human-readable reason Safe Mode engaged.
    pub safe_mode_reason: Option<String>,
}

impl Default for CrashHistory {
    fn default() -> Self {
        Self::new()
    }
}

impl CrashHistory {
    /// Current schema version for `crash_history.json`.
    pub const SCHEMA_VERSION: u32 = 1;

    /// Creates an empty crash history with Safe Mode inactive.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            recent_crashes_epoch_secs: Vec::new(),
            last_recorded_session_id: None,
            safe_mode_active: false,
            safe_mode_reason: None,
        }
    }

    /// Returns the `.bak` sibling path for `path`.
    #[must_use]
    pub fn backup_sibling_path(path: &Path) -> PathBuf {
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("crash_history.json");
        path.with_file_name(format!("{file_name}.bak"))
    }

    /// Removes both `path` and its `.bak` sibling file.
    pub fn remove_with_backup(path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(Self::backup_sibling_path(path));
    }

    /// Records a crash for `session_id` (idempotent on repeated `session_id`) and checks Safe Mode.
    ///
    /// Returns `true` if Safe Mode is active after recording.
    pub fn record_crash(
        &mut self,
        session_id: u64,
        now_epoch_secs: u64,
        window_secs: u64,
        threshold: u32,
        reason: impl Into<String>,
    ) -> bool {
        if self.last_recorded_session_id == Some(session_id) {
            return self.safe_mode_active;
        }
        self.last_recorded_session_id = Some(session_id);
        let cutoff = now_epoch_secs.saturating_sub(window_secs);
        self.recent_crashes_epoch_secs.retain(|&ts| ts >= cutoff);
        self.recent_crashes_epoch_secs.push(now_epoch_secs);
        if self.recent_crashes_epoch_secs.len() > MAX_CRASH_RECORDS {
            let excess = self.recent_crashes_epoch_secs.len() - MAX_CRASH_RECORDS;
            self.recent_crashes_epoch_secs.drain(0..excess);
        }
        if self.recent_crashes_epoch_secs.len() >= threshold.max(1) as usize {
            self.safe_mode_active = true;
            if self.safe_mode_reason.is_none() {
                self.safe_mode_reason = Some(reason.into());
            }
        }
        self.safe_mode_active
    }

    /// Clears Safe Mode and resets the recent crash window on explicit user action.
    pub fn clear_safe_mode(&mut self) {
        self.safe_mode_active = false;
        self.safe_mode_reason = None;
        self.recent_crashes_epoch_secs.clear();
    }

    /// Counts crashes inside `[now_epoch_secs - window_secs, now_epoch_secs]`.
    #[must_use]
    pub fn recent_crash_count(&self, now_epoch_secs: u64, window_secs: u64) -> u32 {
        let cutoff = now_epoch_secs.saturating_sub(window_secs);
        u32::try_from(
            self.recent_crashes_epoch_secs
                .iter()
                .filter(|&&ts| ts >= cutoff)
                .count(),
        )
        .unwrap_or(u32::MAX)
    }

    /// Derives a non-zero synthetic session ID distinct from `last_recorded_session_id`
    /// for corrupt-journal recoveries occurring within the same wall-clock second.
    #[must_use]
    pub fn distinct_corrupt_session_id(&self, now_epoch_secs: u64) -> u64 {
        let subsec = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::from(d.subsec_nanos()));
        let mut id = (now_epoch_secs << 20) ^ subsec ^ 0xC000_0000_0000_0001;
        if id == 0 || Some(id) == self.last_recorded_session_id {
            id = self
                .last_recorded_session_id
                .unwrap_or(0)
                .wrapping_add(1)
                .max(1);
        }
        id
    }

    /// Loads `crash_history.json` from `path` if present.
    pub fn load(path: &Path) -> Result<Option<Self>, CoreError> {
        let bytes = match fs::read(path) {
            Ok(data) => data,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(CoreError::Io(format!(
                    "failed to read crash history '{}': {err}",
                    path.display()
                )));
            }
        };
        let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        let parsed = serde_json::from_slice::<Self>(slice).map_err(|err| {
            CoreError::Serialization(format!(
                "failed to parse crash history '{}': {err}",
                path.display()
            ))
        })?;
        if parsed.schema_version != Self::SCHEMA_VERSION {
            return Err(CoreError::Serialization(format!(
                "unsupported crash_history schema_version {} in '{}'",
                parsed.schema_version,
                path.display()
            )));
        }
        Ok(Some(parsed))
    }

    /// Loads `path` with `.bak` fallback and corrupt-file quarantine.
    pub fn load_with_recovery(path: &Path) -> Result<Self, CoreError> {
        match Self::load(path) {
            Ok(Some(history)) => return Ok(history),
            Ok(None) => {}
            Err(_) => {
                let _ = quarantine_corrupt_file(path);
            }
        }
        let bak_path = Self::backup_sibling_path(path);
        match Self::load(&bak_path) {
            Ok(Some(bak)) => {
                bak.save_atomic(path)?;
                Ok(bak)
            }
            Ok(None) => Ok(Self::new()),
            Err(_) => {
                let _ = quarantine_corrupt_file(&bak_path);
                Ok(Self::new())
            }
        }
    }

    /// Persists `crash_history.json` atomically to `path` and updates `.bak`.
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        ensure_parent_dir(path)?;
        let payload = serde_json::to_vec_pretty(self).map_err(|err| {
            CoreError::Serialization(format!("failed to serialize crash history: {err}"))
        })?;
        write_atomic_bytes(path, &payload)?;
        write_atomic_bytes(&Self::backup_sibling_path(path), &payload)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    fn temp_dir_guard(label: &str) -> (PathBuf, impl FnOnce()) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "deskr_crash_hist_{label}_{}_{seq}_{nanos}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        let dir_clean = dir.clone();
        (dir, move || {
            let _ = fs::remove_dir_all(dir_clean);
        })
    }

    #[test]
    fn safe_mode_triggers_at_3_crashes_within_300s_and_dedups_session() {
        let mut h = CrashHistory::new();
        assert!(!h.record_crash(10, 1000, 300, 3, "crash 1"));
        // Duplicate session_id 10 does not increment count.
        assert!(!h.record_crash(10, 1001, 300, 3, "dup"));
        assert_eq!(h.recent_crashes_epoch_secs.len(), 1);

        assert!(!h.record_crash(11, 1100, 300, 3, "crash 2"));
        assert!(h.record_crash(12, 1299, 300, 3, "crash 3"));
        assert!(h.safe_mode_active);
        assert_eq!(h.recent_crash_count(1299, 300), 3);

        h.clear_safe_mode();
        assert!(!h.safe_mode_active);
        assert!(h.recent_crashes_epoch_secs.is_empty());
    }

    #[test]
    fn old_crashes_outside_300s_window_are_pruned() {
        let mut h = CrashHistory::new();
        assert!(!h.record_crash(1, 100, 300, 3, "old 1"));
        assert!(!h.record_crash(2, 200, 300, 3, "old 2"));
        // At t=501, cutoff is 201 -> both old crashes expire!
        assert!(!h.record_crash(3, 501, 300, 3, "new 1"));
        assert!(!h.safe_mode_active);
        assert_eq!(h.recent_crashes_epoch_secs, vec![501]);
    }

    #[test]
    fn atomic_save_and_corrupt_recovery_work() {
        let (dir, cleanup) = temp_dir_guard("recover");
        let path = dir.join("crash_history.json");
        let mut h = CrashHistory::new();
        h.record_crash(1, 500, 300, 3, "boom");
        assert!(h.save_atomic(&path).is_ok());

        assert!(fs::write(&path, b"{corrupt").is_ok());
        let recovered = CrashHistory::load_with_recovery(&path);
        assert_eq!(recovered, Ok(h));

        CrashHistory::remove_with_backup(&path);
        cleanup();
    }
}
