//! Atomic state journaling for reversible desktop modifications and crash recovery.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::brand::PRODUCT_NAME;

/// Mechanism used by `deskr` to hide native desktop icons while active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IconHideMechanism {
    /// Ephemeral `ShowWindowAsync(SW_HIDE / SW_SHOW)` on `SHELLDLL_DefView`.
    WindowVisibility,
    /// Persistent `HideIcons` registry / `SHGetSetSettings` fallback.
    RegistryHideIcons,
    /// Native desktop icons were not modified by `deskr`.
    #[default]
    None,
}

/// Captured pre-modification desktop icon state used for safe restoration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopIconSnapshot {
    /// Original `HKCU\...\Explorer\Advanced\HideIcons` DWORD value, if present.
    pub original_registry_hide_icons: Option<u32>,
    /// Original `SHELLSTATE.fHideIcons` flag from `SHGetSetSettings`.
    pub original_f_hide_icons: bool,
    /// Original visibility of `SHELLDLL_DefView` prior to `deskr` modification.
    pub original_defview_visible: bool,
    /// Original visibility of `SysListView32` prior to `deskr` modification.
    pub original_listview_visible: bool,
    /// Mechanism applied when hiding desktop icons.
    pub mechanism: IconHideMechanism,
    /// Whether `deskr` actively modified icon visibility during this session.
    pub modified_by_deskr: bool,
}

/// Persistent session journal written atomically before modifying OS state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateJournal {
    /// Journal schema version for forward-compatible migrations.
    pub schema_version: u32,
    /// Monotonic or timestamp-derived session identifier.
    pub session_id: u64,
    /// Process ID of the `--host` process owning this session.
    pub host_pid: u32,
    /// Unix epoch timestamp in seconds when the session began.
    pub started_at_epoch_secs: u64,
    /// Set to `true` only after graceful restoration completes.
    pub clean_exit: bool,
    /// Desktop icon baseline captured before hiding icons.
    pub desktop_icons: Option<DesktopIconSnapshot>,
}

impl StateJournal {
    /// Current schema version for `journal.json`.
    pub const SCHEMA_VERSION: u32 = 1;

    /// Creates a new active (`clean_exit = false`) journal entry for a host session.
    #[must_use]
    pub const fn new(session_id: u64, host_pid: u32, started_at_epoch_secs: u64) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            session_id,
            host_pid,
            started_at_epoch_secs,
            clean_exit: false,
            desktop_icons: None,
        }
    }

    /// Returns `true` when the previous session exited uncleanly after modifying OS state.
    #[must_use]
    pub fn needs_recovery(&self) -> bool {
        !self.clean_exit
            && self
                .desktop_icons
                .as_ref()
                .is_some_and(|snapshot| snapshot.modified_by_deskr)
    }

    /// Loads `journal.json` from `path`, returning `Ok(None)` when absent.
    pub fn load(path: &Path) -> Result<Option<Self>, CoreError> {
        let bytes = match fs::read(path) {
            Ok(data) => data,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(CoreError::Io(format!(
                    "failed to read journal '{}': {err}",
                    path.display()
                )));
            }
        };
        let journal = serde_json::from_slice::<Self>(&bytes).map_err(|err| {
            CoreError::Serialization(format!(
                "failed to parse journal '{}': {err}",
                path.display()
            ))
        })?;
        Ok(Some(journal))
    }

    /// Persists the journal atomically using a temporary sibling file, `sync_all`, and rename.
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|err| {
                CoreError::Io(format!(
                    "failed to create journal dir '{}': {err}",
                    parent.display()
                ))
            })?;
        }
        let payload = serde_json::to_vec_pretty(self).map_err(|err| {
            CoreError::Serialization(format!("failed to serialize journal: {err}"))
        })?;
        let tmp_path = temp_sibling_path(path);
        write_and_sync(&tmp_path, &payload)?;
        if let Err(err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(CoreError::Io(format!(
                "failed to atomically replace '{}': {err}",
                path.display()
            )));
        }
        Ok(())
    }
}

fn temp_sibling_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("journal.json");
    let pid = std::process::id();
    target.with_file_name(format!("{file_name}.tmp.{pid}"))
}

fn write_and_sync(tmp_path: &Path, payload: &[u8]) -> Result<(), CoreError> {
    let mut file = File::create(tmp_path).map_err(|err| {
        CoreError::Io(format!(
            "failed to create temp journal '{}': {err}",
            tmp_path.display()
        ))
    })?;
    if let Err(err) = file.write_all(payload).and_then(|()| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(tmp_path);
        return Err(CoreError::Io(format!(
            "failed to write/sync temp journal '{}': {err}",
            tmp_path.display()
        )));
    }
    Ok(())
}

/// Resolves the canonical `journal.json` path honoring `portable.flag` beside the executable.
#[must_use]
pub fn default_journal_path(exe_dir: Option<&Path>, local_app_data: Option<&Path>) -> PathBuf {
    if let Some(dir) = exe_dir
        && dir.join("portable.flag").is_file()
    {
        return dir.join("data").join("journal.json");
    }
    if let Some(app_data) = local_app_data {
        return app_data.join(PRODUCT_NAME).join("journal.json");
    }
    PathBuf::from("journal.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(".test_tmp_unused");
        let _ = dir;
        std::env::temp_dir().join(format!("deskr_core_{label}_{}_{nanos}", std::process::id()))
    }

    #[test]
    fn missing_journal_returns_none() {
        let dir = scratch_dir("missing");
        let path = dir.join("journal.json");
        let loaded = StateJournal::load(&path);
        assert_eq!(loaded, Ok(None));
    }

    #[test]
    fn save_atomic_and_load_roundtrip_overwrites_cleanly() {
        let dir = scratch_dir("roundtrip");
        let path = dir.join("nested").join("journal.json");

        let mut journal = StateJournal::new(99, 4242, 1_700_000_000);
        journal.desktop_icons = Some(DesktopIconSnapshot {
            original_registry_hide_icons: Some(0),
            original_f_hide_icons: false,
            original_defview_visible: true,
            original_listview_visible: true,
            mechanism: IconHideMechanism::WindowVisibility,
            modified_by_deskr: true,
        });
        assert!(journal.save_atomic(&path).is_ok());

        let loaded = StateJournal::load(&path);
        assert_eq!(loaded, Ok(Some(journal.clone())));

        journal.clean_exit = true;
        assert!(journal.save_atomic(&path).is_ok());
        let reloaded = StateJournal::load(&path);
        assert_eq!(reloaded, Ok(Some(journal)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn needs_recovery_tracks_clean_exit_and_modified_flag() {
        let mut journal = StateJournal::new(1, 100, 10);
        assert!(!journal.needs_recovery());

        journal.desktop_icons = Some(DesktopIconSnapshot {
            original_registry_hide_icons: Some(0),
            original_f_hide_icons: false,
            original_defview_visible: true,
            original_listview_visible: true,
            mechanism: IconHideMechanism::WindowVisibility,
            modified_by_deskr: false,
        });
        assert!(!journal.needs_recovery());

        if let Some(icons) = journal.desktop_icons.as_mut() {
            icons.modified_by_deskr = true;
        }
        assert!(journal.needs_recovery());

        journal.clean_exit = true;
        assert!(!journal.needs_recovery());
    }

    #[test]
    fn portable_flag_redirects_journal_path() {
        let dir = scratch_dir("portable");
        assert!(fs::create_dir_all(&dir).is_ok());
        assert!(fs::write(dir.join("portable.flag"), b"").is_ok());
        let local_app_data = dir.join("local");
        let resolved = default_journal_path(Some(&dir), Some(&local_app_data));
        assert_eq!(resolved, dir.join("data").join("journal.json"));

        let _ = fs::remove_file(dir.join("portable.flag"));
        let non_portable = default_journal_path(Some(&dir), Some(&local_app_data));
        assert_eq!(
            non_portable,
            local_app_data.join("deskr").join("journal.json")
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
