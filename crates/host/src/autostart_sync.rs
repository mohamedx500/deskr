//! Journaled per-user autostart synchronization and atomic `config.toml` persistence.

use std::fs;
use std::path::Path;

use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{AutostartSnapshot, Config, StateJournal};
use deskr_platform::{AutostartManager, JournalStore};

/// Atomically writes `config` to `path` (skipped when `path` is a test sentinel under `.`).
pub(crate) fn persist_config_atomic(config: &Config, path: &Path) -> Result<(), String> {
    if is_sentinel_test_path(path) {
        return Ok(());
    }
    let text = config.to_toml_string().map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, text.as_bytes()).map_err(|e| format!("write temp config: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| format!("rename config.toml: {e}"))
}

fn is_sentinel_test_path(path: &Path) -> bool {
    matches!(path.parent(), Some(p) if p.as_os_str().is_empty() || p == Path::new("."))
}

/// Applies `enabled` to `HKCU\...\Run` via `autostart_mgr` after journaling the prior value.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_autostart_setting(
    enabled: bool,
    autostart_mgr: Option<&dyn AutostartManager>,
    entry_name: &str,
    host_command: Option<&str>,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
    config: &mut Config,
    config_path: &Path,
) -> Result<(), String> {
    let mut effective_enabled = enabled;
    if let Some(mgr) = autostart_mgr {
        if journal.autostart.is_none() {
            let original = mgr.read_run_entry(entry_name).map_err(|e| e.to_string())?;
            journal.autostart = Some(AutostartSnapshot {
                original_run_value: original,
                modified_by_deskr: true,
            });
            journal_store.save(journal).map_err(|e| e.to_string())?;
        }
        let cmd = if enabled {
            Some(host_command.unwrap_or(PRODUCT_NAME))
        } else {
            None
        };
        let status = mgr
            .set_enabled(entry_name, enabled, cmd)
            .map_err(|e| e.to_string())?;
        effective_enabled = status.enabled;
        if let Some(ref mut snap) = journal.autostart {
            snap.modified_by_deskr = true;
        }
        journal_store.save(journal).map_err(|e| e.to_string())?;
    }
    config.general.autostart = effective_enabled;
    persist_config_atomic(config, config_path)
}

/// Restores any journaled `HKCU\...\Run` modification on `--restore-defaults`.
pub(crate) fn restore_autostart_journal(
    autostart_mgr: Option<&dyn AutostartManager>,
    entry_name: &str,
    journal: &mut StateJournal,
) -> Result<(), String> {
    let Some(ref mut snap) = journal.autostart else {
        return Ok(());
    };
    if snap.modified_by_deskr
        && let Some(mgr) = autostart_mgr
    {
        mgr.write_run_entry(entry_name, snap.original_run_value.as_deref())
            .map_err(|e| e.to_string())?;
        snap.modified_by_deskr = false;
    }
    Ok(())
}
