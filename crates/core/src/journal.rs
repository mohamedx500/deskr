//! Write-ahead durable state journaling for reversible desktop modifications and crash recovery.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::cursors::CursorSnapshot;
use crate::journal_io::upgrade_v1_in_place;
pub use crate::journal_io::{
    default_journal_path, should_guard_replay, should_restore_desktop_icons,
};
pub(crate) use crate::journal_io::{
    ensure_parent_dir, quarantine_corrupt_file, write_atomic_bytes,
};
use crate::preblur::WallpaperPosition;
use crate::shell_identity::JournaledDesktopItem;
use crate::themes::PersonalizationSnapshot;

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

/// Lifecycle phase of a write-ahead [`StateJournal`] session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum JournalPhase {
    /// Journal persisted immediately prior to applying OS Shell mutations.
    PendingMutation,
    /// Session is live with reversible OS state tracked.
    #[default]
    Active,
    /// Recovery actor is actively replaying restoration under the journal lock.
    Recovering,
    /// All Deskr-owned OS modifications were restored cleanly.
    CleanExit,
}

/// Process role that completed recovery of an incomplete session journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryActor {
    /// Zero-CPU `--guard` watchdog immediately after abnormal `--host` termination.
    Guard,
    /// Next `--host` startup self-heal (e.g. after dual crash of `--host` + `--guard`).
    StartupSelfHeal,
    /// Explicit `--restore-defaults` CLI or IPC command.
    RestoreDefaultsCli,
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
    /// Original `HKCU\Control Panel\Desktop\JPEGImportQuality` DWORD (`None` if absent).
    #[serde(default)]
    pub original_jpeg_quality: Option<u32>,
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

/// Persistent write-ahead session journal written atomically before modifying OS state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateJournal {
    /// Journal schema version (`2`; loads and upgrades `1` transparently).
    pub schema_version: u32,
    /// Monotonic or timestamp-derived session identifier.
    pub session_id: u64,
    /// Strictly monotonic write generation counter for lock/replay fencing.
    #[serde(default = "default_generation")]
    pub generation: u64,
    /// Process ID of the `--host` process owning this session.
    pub host_pid: u32,
    /// Unix epoch timestamp in seconds when the session began.
    pub started_at_epoch_secs: u64,
    /// Unix epoch timestamp in seconds of the most recent journal mutation.
    #[serde(default)]
    pub updated_at_epoch_secs: u64,
    /// Write-ahead lifecycle phase.
    #[serde(default)]
    pub phase: JournalPhase,
    /// Set to `true` only after graceful restoration completes.
    pub clean_exit: bool,
    /// Set to `true` when `--guard` restored this session after an unclean exit, so `--host`
    /// still attributes the crash for Safe Mode even though `clean_exit` was cleared.
    #[serde(default)]
    pub recovered_by_guard: bool,
    /// Explicit actor that performed recovery, if any.
    #[serde(default)]
    pub recovery_actor: Option<RecoveryActor>,
    /// Last observed `explorer.exe` PID owning `SHELLDLL_DefView` (for restart reconciliation).
    #[serde(default)]
    pub observed_explorer_pid: Option<u32>,
    /// Desktop icon baseline captured before hiding icons.
    pub desktop_icons: Option<DesktopIconSnapshot>,
    /// Captured desktop item persistent identities, original coordinates, monitor, and DPI context.
    #[serde(default)]
    pub desktop_item_contexts: Vec<JournaledDesktopItem>,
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

const fn default_generation() -> u64 {
    1
}

impl StateJournal {
    /// Current schema version for `journal.json` (`v2`, backward-compatible with `v1`).
    pub const SCHEMA_VERSION: u32 = 2;
    /// Minimum schema version transparently upgraded on load.
    pub const MIN_SUPPORTED_SCHEMA_VERSION: u32 = 1;

    /// Creates a new active (`clean_exit = false`, `generation = 1`) journal for a host session.
    #[must_use]
    pub const fn new(session_id: u64, host_pid: u32, started_at_epoch_secs: u64) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            session_id,
            generation: 1,
            host_pid,
            started_at_epoch_secs,
            updated_at_epoch_secs: started_at_epoch_secs,
            phase: JournalPhase::Active,
            clean_exit: false,
            recovered_by_guard: false,
            recovery_actor: None,
            observed_explorer_pid: None,
            desktop_icons: None,
            desktop_item_contexts: Vec::new(),
            autostart: None,
            wallpaper: None,
            cursors: None,
            personalization: None,
        }
    }

    /// Advances the monotonic generation counter and timestamp prior to a write-ahead flush.
    pub fn bump_generation(&mut self, now_epoch_secs: u64) {
        self.generation = self.generation.saturating_add(1).max(1);
        self.updated_at_epoch_secs = now_epoch_secs.max(self.updated_at_epoch_secs);
    }

    /// Marks the journal cleanly recovered by `actor` and advances `generation`.
    pub fn mark_recovered(&mut self, actor: RecoveryActor, now_epoch_secs: u64) {
        self.phase = JournalPhase::CleanExit;
        self.clean_exit = true;
        self.recovery_actor = Some(actor);
        self.recovered_by_guard = actor == RecoveryActor::Guard;
        self.bump_generation(now_epoch_secs);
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

    /// Loads `journal.json` from `path`, stripping UTF-8 BOM and upgrading `v1 -> v2` cleanly.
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
        let mut journal = serde_json::from_slice::<Self>(slice).map_err(|err| {
            CoreError::Serialization(format!(
                "failed to parse journal '{}': {err}",
                path.display()
            ))
        })?;
        if journal.schema_version < Self::MIN_SUPPORTED_SCHEMA_VERSION
            || journal.schema_version > Self::SCHEMA_VERSION
        {
            return Err(CoreError::Serialization(format!(
                "unsupported journal schema_version {} in '{}' (expected {}..={})",
                journal.schema_version,
                path.display(),
                Self::MIN_SUPPORTED_SCHEMA_VERSION,
                Self::SCHEMA_VERSION
            )));
        }
        upgrade_v1_in_place(&mut journal);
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

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
