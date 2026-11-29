//! Atomic state journaling for reversible desktop modifications and crash recovery.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::cursors::CursorSnapshot;
use crate::preblur::WallpaperPosition;
use crate::themes::PersonalizationSnapshot;

static TEMP_WRITE_SEQ: AtomicU64 = AtomicU64::new(1);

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

/// Captured pre-modification per-user autostart registry entry (`HKCU\...\Run\deskr`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AutostartSnapshot {
    /// Prior `Run\deskr` string value before `deskr` modified it, or `None` if absent.
    pub original_run_value: Option<String>,
    /// Whether `deskr` actively created or modified the `Run\deskr` entry.
    pub modified_by_deskr: bool,
}

/// Per-monitor wallpaper path recorded inside [`WallpaperSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallpaperMonitorEntry {
    /// Shell monitor device path or stable identifier.
    pub monitor_id: String,
    /// Original image path assigned to this monitor (`None` if unset/solid).
    pub image_path: Option<String>,
}

/// Captured pre-modification OS desktop wallpaper state (`IDesktopWallpaper` + `SPI_GETDESKWALLPAPER`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WallpaperSnapshot {
    /// Original per-monitor wallpaper assignments.
    pub per_monitor: Vec<WallpaperMonitorEntry>,
    /// Original global fallback wallpaper path.
    pub global_image_path: Option<String>,
    /// Original OS fit mode (`DWPOS_*`).
    pub original_position: WallpaperPosition,
    /// Original solid desktop background color (`0x00RRGGBB`).
    pub original_bg_rgb: u32,
    /// Whether `deskr` actively mutated the OS wallpaper during this session.
    pub modified_by_deskr: bool,
}

/// Outcome of loading `journal.json` with `.bak` fallback and corrupt-file quarantine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalRecovery {
    /// Neither primary journal nor `.bak` backup existed.
    Missing,
    /// Primary journal parsed and validated cleanly.
    Loaded(StateJournal),
    /// Primary journal was missing or corrupt; recovered from `.bak` and healed primary.
    RecoveredFromBackup {
        /// Valid journal recovered from the `.bak` sibling file.
        journal: StateJournal,
        /// Path of the quarantined primary journal, if a corrupt primary existed.
        quarantined_primary: Option<PathBuf>,
    },
    /// Corrupt journal file(s) were quarantined and no valid `.bak` backup existed.
    CorruptQuarantined {
        /// Paths of quarantined primary and/or backup journal files.
        quarantined_paths: Vec<PathBuf>,
    },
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
    /// Set to `true` when `--guard` restored this session after an unclean exit, so `--host`
    /// still attributes the crash for Safe Mode even though `clean_exit` was cleared.
    #[serde(default)]
    pub recovered_by_guard: bool,
    /// Desktop icon baseline captured before hiding icons.
    pub desktop_icons: Option<DesktopIconSnapshot>,
    /// Per-user autostart baseline captured before mutating `HKCU\...\Run\deskr`.
    #[serde(default)]
    pub autostart: Option<AutostartSnapshot>,
    /// Desktop wallpaper baseline captured before mutating `IDesktopWallpaper`.
    #[serde(default)]
    pub wallpaper: Option<WallpaperSnapshot>,
    /// System cursor scheme baseline captured before mutating `HKCU\Control Panel\Cursors`.
    #[serde(default)]
    pub cursors: Option<CursorSnapshot>,
    /// User-mode taskbar and desktop icon personalization baseline (`M2.4`).
    #[serde(default)]
    pub personalization: Option<PersonalizationSnapshot>,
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
            recovered_by_guard: false,
            desktop_icons: None,
            autostart: None,
            wallpaper: None,
            cursors: None,
            personalization: None,
        }
    }

    /// Returns `true` when the previous session exited uncleanly after modifying OS state.
    #[must_use]
    pub fn needs_recovery(&self) -> bool {
        let icons_dirty = self
            .desktop_icons
            .as_ref()
            .is_some_and(|snapshot| snapshot.modified_by_deskr);
        let wallpaper_dirty = self
            .wallpaper
            .as_ref()
            .is_some_and(|snapshot| snapshot.modified_by_deskr);
        let cursors_dirty = self
            .cursors
            .as_ref()
            .is_some_and(|snapshot| snapshot.modified_by_deskr);
        let pers_dirty = self
            .personalization
            .as_ref()
            .is_some_and(|snapshot| snapshot.modified_by_deskr);
        !self.clean_exit && (icons_dirty || wallpaper_dirty || cursors_dirty || pers_dirty)
    }

    /// Returns the last-known-good `.bak` sibling path for `path`.
    #[must_use]
    pub fn backup_sibling_path(path: &Path) -> PathBuf {
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("journal.json");
        path.with_file_name(format!("{file_name}.bak"))
    }

    /// Removes both `path` and its `.bak` sibling file (best-effort cleanup for tests/spikes).
    pub fn remove_with_backup(path: &Path) {
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(Self::backup_sibling_path(path));
    }

    /// Loads `journal.json` from `path`, stripping UTF-8 BOM and validating `schema_version`.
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
        let slice = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
        let journal = serde_json::from_slice::<Self>(slice).map_err(|err| {
            CoreError::Serialization(format!(
                "failed to parse journal '{}': {err}",
                path.display()
            ))
        })?;
        if journal.schema_version != Self::SCHEMA_VERSION {
            return Err(CoreError::Serialization(format!(
                "unsupported journal schema_version {} in '{}' (expected {})",
                journal.schema_version,
                path.display(),
                Self::SCHEMA_VERSION
            )));
        }
        Ok(Some(journal))
    }

    /// Loads `path` with corrupt-file quarantine and automatic `.bak` LKG recovery.
    pub fn load_with_recovery(path: &Path) -> Result<JournalRecovery, CoreError> {
        let quarantined_primary = match Self::load(path) {
            Ok(Some(journal)) => return Ok(JournalRecovery::Loaded(journal)),
            Ok(None) => None,
            Err(_) => quarantine_corrupt_file(path),
        };
        let bak_path = Self::backup_sibling_path(path);
        match Self::load(&bak_path) {
            Ok(Some(bak)) => {
                bak.save_atomic(path)?;
                Ok(JournalRecovery::RecoveredFromBackup {
                    journal: bak,
                    quarantined_primary,
                })
            }
            Ok(None) => Ok(match quarantined_primary {
                Some(q_path) => JournalRecovery::CorruptQuarantined {
                    quarantined_paths: vec![q_path],
                },
                None => JournalRecovery::Missing,
            }),
            Err(_) => {
                let mut quarantined_paths = Vec::new();
                if let Some(q_primary) = quarantined_primary {
                    quarantined_paths.push(q_primary);
                }
                if let Some(q_bak) = quarantine_corrupt_file(&bak_path) {
                    quarantined_paths.push(q_bak);
                }
                Ok(JournalRecovery::CorruptQuarantined { quarantined_paths })
            }
        }
    }

    /// Persists the journal atomically to `path` and updates its `.bak` LKG sibling.
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        ensure_parent_dir(path)?;
        let payload = serde_json::to_vec_pretty(self).map_err(|err| {
            CoreError::Serialization(format!("failed to serialize journal: {err}"))
        })?;
        write_atomic_bytes(path, &payload)?;
        write_atomic_bytes(&Self::backup_sibling_path(path), &payload)?;
        Ok(())
    }
}

pub(crate) fn ensure_parent_dir(path: &Path) -> Result<(), CoreError> {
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
    Ok(())
}

fn unique_suffix() -> String {
    let pid = std::process::id();
    let seq = TEMP_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{pid}.{seq}.{nanos}")
}

fn temp_sibling_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("journal.json");
    target.with_file_name(format!("{file_name}.tmp.{}", unique_suffix()))
}

fn corrupt_sibling_path(target: &Path) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("journal.json");
    target.with_file_name(format!("{file_name}.corrupt.{}", unique_suffix()))
}

pub(crate) fn quarantine_corrupt_file(path: &Path) -> Option<PathBuf> {
    let dest = corrupt_sibling_path(path);
    if fs::rename(path, &dest).is_ok() {
        return Some(dest);
    }
    if fs::remove_file(path).is_ok() {
        return Some(path.to_path_buf());
    }
    None
}

pub(crate) fn write_atomic_bytes(target: &Path, payload: &[u8]) -> Result<(), CoreError> {
    let tmp_path = temp_sibling_path(target);
    write_and_sync(&tmp_path, payload)?;
    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io(format!(
            "failed to atomically replace '{}': {err}",
            target.display()
        )));
    }
    Ok(())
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
    if exe_dir.is_none() && local_app_data.is_none() {
        return PathBuf::from("journal.json");
    }
    crate::paths::StoragePaths::resolve(exe_dir, local_app_data).journal_json
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
