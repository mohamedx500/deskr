#![forbid(unsafe_code)]
//! Resident `--host` mode entrypoint and session lifecycle for `deskr`.

use deskr_anim::SpringParams;
use deskr_core::brand::PRODUCT_NAME;
use deskr_core::{DesktopIconSnapshot, IconHideMechanism, JournalRecovery, StateJournal};
use deskr_features::FeatureError;
use deskr_ipc::PROTOCOL_VERSION;
use deskr_platform::{DesktopHost, JournalStore, PlatformError};
use deskr_plugin_api::PLUGIN_API_VERSION;
use deskr_plugin_host::PluginHost;
use deskr_ui_kit::LayoutDirection;
use thiserror::Error;

/// Errors returned by the `--host` mode lifecycle.
#[derive(Debug, Error)]
pub enum HostError {
    /// Feature lifecycle failure.
    #[error("feature failure: {0}")]
    Feature(#[from] FeatureError),
    /// Platform host failure.
    #[error("platform failure: {0}")]
    Platform(#[from] PlatformError),
}

/// Starts the `--host` mode stub with the provided platform host adapter.
pub fn run(host: &mut dyn DesktopHost, dry_run: bool) -> Result<(), HostError> {
    let _plugins = PluginHost::default();
    let _spring = SpringParams::default();
    let _dir = LayoutDirection::Ltr;
    tracing::info!(
        product = PRODUCT_NAME,
        backend = host.backend_name(),
        ipc_version = PROTOCOL_VERSION,
        plugin_api = PLUGIN_API_VERSION,
        dry_run,
        "initialized host mode"
    );
    Ok(())
}

/// Performs startup self-heal if an existing `journal.json` indicates an unclean exit or corruption.
///
/// Returns `Ok(true)` if restoration or orphaned-icon recovery ran, `Ok(false)` otherwise.
pub fn startup_self_heal(journal_store: &dyn JournalStore) -> Result<bool, HostError> {
    match journal_store.load_recoverable()? {
        JournalRecovery::Loaded(existing) => heal_loaded_journal(journal_store, &existing),
        JournalRecovery::RecoveredFromBackup {
            journal: existing,
            quarantined_primary,
        } => {
            tracing::warn!(
                quarantined = ?quarantined_primary,
                previous_pid = existing.host_pid,
                "recovered journal from .bak during startup self-heal"
            );
            heal_loaded_journal(journal_store, &existing)
        }
        JournalRecovery::CorruptQuarantined { quarantined_paths } => {
            tracing::warn!(
                quarantined = ?quarantined_paths,
                "quarantined corrupt journal(s) on startup; checking orphaned icons"
            );
            journal_store.recover_orphaned_icons()?;
            Ok(true)
        }
        JournalRecovery::Missing => Ok(false),
    }
}

fn heal_loaded_journal(
    journal_store: &dyn JournalStore,
    existing: &StateJournal,
) -> Result<bool, HostError> {
    if existing.needs_recovery() {
        tracing::warn!(
            previous_pid = existing.host_pid,
            session_id = existing.session_id,
            "unclean previous session detected; executing startup self-heal"
        );
        journal_store.restore_defaults()?;
        return Ok(true);
    }
    Ok(false)
}

/// Captures baseline icon state, writes an active `journal.json`, and optionally hides icons.
pub fn begin_session(
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    session_id: u64,
    host_pid: u32,
    started_at_epoch_secs: u64,
    hide_icons: bool,
) -> Result<StateJournal, HostError> {
    let _healed = startup_self_heal(journal_store)?;
    let baseline = host.desktop_icon_state()?;
    let should_hide = hide_icons && baseline.defview_visible;

    let mut journal = StateJournal::new(session_id, host_pid, started_at_epoch_secs);
    journal.desktop_icons = Some(DesktopIconSnapshot {
        original_registry_hide_icons: baseline.registry_hide_icons,
        original_f_hide_icons: baseline.shell_hide_icons,
        original_defview_visible: baseline.defview_visible,
        original_listview_visible: baseline.listview_visible,
        mechanism: if should_hide {
            IconHideMechanism::WindowVisibility
        } else {
            IconHideMechanism::None
        },
        modified_by_deskr: should_hide,
    });
    journal_store.save(&journal)?;

    if should_hide {
        host.set_desktop_icons_visible(false)?;
    }
    Ok(journal)
}

/// Gracefully restores desktop icons modified by this session and marks `clean_exit = true`.
pub fn end_session(
    host: &mut dyn DesktopHost,
    journal_store: &dyn JournalStore,
    journal: &mut StateJournal,
) -> Result<(), HostError> {
    if let Some(ref icons) = journal.desktop_icons
        && icons.modified_by_deskr
        && icons.original_defview_visible
    {
        host.set_desktop_icons_visible(true)?;
    }
    journal.clean_exit = true;
    journal_store.save(journal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskr_core::BoxId;
    use deskr_platform::DesktopIconState;
    use std::cell::RefCell;

    struct MockHost {
        defview_visible: bool,
    }

    impl DesktopHost for MockHost {
        fn backend_name(&self) -> &'static str {
            "test-host"
        }

        fn register_box_surface(&mut self, _box_id: BoxId) -> Result<(), PlatformError> {
            Ok(())
        }

        fn desktop_icon_state(&self) -> Result<DesktopIconState, PlatformError> {
            Ok(DesktopIconState {
                registry_hide_icons: Some(0),
                shell_hide_icons: false,
                defview_visible: self.defview_visible,
                listview_visible: self.defview_visible,
            })
        }

        fn set_desktop_icons_visible(&mut self, visible: bool) -> Result<(), PlatformError> {
            self.defview_visible = visible;
            Ok(())
        }
    }

    struct MockJournalStore<'a> {
        host: RefCell<&'a mut MockHost>,
        saved: RefCell<Option<StateJournal>>,
        corrupt: bool,
    }

    impl JournalStore for MockJournalStore<'_> {
        fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
            Ok(self.saved.borrow().clone())
        }

        fn save(&self, journal: &StateJournal) -> Result<(), PlatformError> {
            *self.saved.borrow_mut() = Some(journal.clone());
            Ok(())
        }

        fn mark_clean(&self) -> Result<(), PlatformError> {
            if let Some(ref mut j) = *self.saved.borrow_mut() {
                j.clean_exit = true;
            }
            Ok(())
        }

        fn load_recoverable(&self) -> Result<JournalRecovery, PlatformError> {
            if self.corrupt {
                return Ok(JournalRecovery::CorruptQuarantined {
                    quarantined_paths: vec!["journal.json.corrupt".into()],
                });
            }
            Ok(match self.saved.borrow().clone() {
                Some(j) => JournalRecovery::Loaded(j),
                None => JournalRecovery::Missing,
            })
        }

        fn recover_orphaned_icons(&self) -> Result<(), PlatformError> {
            self.host.borrow_mut().defview_visible = true;
            Ok(())
        }

        fn restore_defaults(&self) -> Result<(), PlatformError> {
            if let Some(ref mut j) = *self.saved.borrow_mut() {
                if let Some(ref icons) = j.desktop_icons
                    && icons.modified_by_deskr
                    && icons.original_defview_visible
                {
                    self.host.borrow_mut().defview_visible = true;
                }
                j.clean_exit = true;
            }
            Ok(())
        }
    }

    #[test]
    fn host_run_succeeds_in_dry_run() {
        let mut stub = MockHost {
            defview_visible: true,
        };
        assert!(run(&mut stub, true).is_ok());
    }

    #[test]
    fn startup_self_heal_restores_before_new_session_snapshot() {
        let mut crashed = StateJournal::new(1, 99, 10);
        crashed.desktop_icons = Some(DesktopIconSnapshot {
            original_registry_hide_icons: Some(0),
            original_f_hide_icons: false,
            original_defview_visible: true,
            original_listview_visible: true,
            mechanism: IconHideMechanism::WindowVisibility,
            modified_by_deskr: true,
        });

        let mut heal_host = MockHost {
            defview_visible: false,
        };
        let store = MockJournalStore {
            host: RefCell::new(&mut heal_host),
            saved: RefCell::new(Some(crashed)),
            corrupt: false,
        };

        assert_eq!(startup_self_heal(&store).ok(), Some(true));
        assert!(store.host.borrow().defview_visible);
        assert!(store.saved.borrow().as_ref().is_some_and(|j| j.clean_exit));
    }

    #[test]
    fn startup_self_heal_recovers_orphaned_icons_when_corrupt_quarantined() {
        let mut heal_host = MockHost {
            defview_visible: false,
        };
        let store = MockJournalStore {
            host: RefCell::new(&mut heal_host),
            saved: RefCell::new(None),
            corrupt: true,
        };
        assert_eq!(startup_self_heal(&store).ok(), Some(true));
        assert!(store.host.borrow().defview_visible);
    }
}
