//! Atomic file write, `.bak` sibling naming, and corrupt-file quarantine helpers for journals.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::CoreError;

static TEMP_WRITE_SEQ: AtomicU64 = AtomicU64::new(1);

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

pub(crate) fn upgrade_v1_in_place(journal: &mut crate::journal::StateJournal) {
    if journal.schema_version == 1 {
        journal.schema_version = crate::journal::StateJournal::SCHEMA_VERSION;
        journal.generation = journal.generation.max(1);
        journal.updated_at_epoch_secs = journal
            .updated_at_epoch_secs
            .max(journal.started_at_epoch_secs);
        journal.phase = if journal.clean_exit {
            crate::journal::JournalPhase::CleanExit
        } else {
            crate::journal::JournalPhase::Active
        };
        if journal.recovered_by_guard && journal.recovery_actor.is_none() {
            journal.recovery_actor = Some(crate::journal::RecoveryActor::Guard);
        }
    }
}

/// Returns `true` ONLY when restoring native desktop icon visibility is safe and will NOT
/// overwrite a newer manual change made by the user in Explorer (`HideIcons = 1` / `fHideIcons`).
#[must_use]
pub fn should_restore_desktop_icons(
    snapshot: &crate::journal::DesktopIconSnapshot,
    current_registry_hide_icons: Option<u32>,
    current_f_hide_icons: bool,
) -> bool {
    if !snapshot.modified_by_deskr || !snapshot.original_defview_visible {
        return false;
    }
    let originally_shown =
        snapshot.original_registry_hide_icons.unwrap_or(0) == 0 && !snapshot.original_f_hide_icons;
    let user_manually_hid =
        current_registry_hide_icons.unwrap_or(0) != 0 || current_f_hide_icons;
    !(originally_shown && user_manually_hid)
}

/// Returns `true` if a `--guard` instance for `(expected_pid, expected_session_id)` owns and
/// should replay `journal`, preventing stale watchdogs from clobbering newer `--host` sessions.
#[must_use]
pub fn should_guard_replay(
    journal: &crate::journal::StateJournal,
    expected_pid: Option<u32>,
    expected_session_id: Option<u64>,
) -> bool {
    if journal.clean_exit || journal.phase == crate::journal::JournalPhase::CleanExit {
        return false;
    }
    if let Some(pid) = expected_pid
        && journal.host_pid != pid
    {
        return false;
    }
    if let Some(sid) = expected_session_id
        && journal.session_id != sid
    {
        return false;
    }
    true
}

/// Resolves the canonical `journal.json` path honoring `portable.flag` beside the executable.
#[must_use]
pub fn default_journal_path(exe_dir: Option<&Path>, local_app_data: Option<&Path>) -> PathBuf {
    if exe_dir.is_none() && local_app_data.is_none() {
        return PathBuf::from("journal.json");
    }
    crate::paths::StoragePaths::resolve(exe_dir, local_app_data).journal_json
}
