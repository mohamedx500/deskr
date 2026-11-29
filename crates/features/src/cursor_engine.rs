//! Custom cursor coordinator (`Feature` impl), `--worker` SVG preparation, and journaled restore (`M2.3`).

use std::collections::BTreeMap;
use std::path::Path;

use deskr_anim::SpringParams;
use deskr_core::{BUILTIN_VECTOR_PACK_ID, CursorConfig, StateJournal, resolve_pack_for_process};
use deskr_platform::{CursorManager, JournalStore};
use deskr_ui_kit::LayoutDirection;

pub use crate::cursor_packs::{
    ensure_builtin_vector_pack, export_cursor_pack_dir, import_cursor_pack_dir,
    list_installed_pack_ids, prepare_role_files, restore_journaled_cursors,
};
use crate::cursor_packs::{ensure_cursor_baseline_journaled, prepare_role_files_for_pack};
use crate::{Feature, FeatureError, FeatureId, FeatureManifest, FeatureState};

type AppliedCursorSig = (String, u16, BTreeMap<String, String>, u32);

/// Event-driven coordinator implementing [`Feature`] for custom Windows cursors (`M2.3`).
#[derive(Debug)]
pub struct CursorEngine {
    manifest: FeatureManifest,
    state: FeatureState,
    applied_sig: Option<AppliedCursorSig>,
}

impl Default for CursorEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl CursorEngine {
    /// Creates an uninitialized disabled cursor engine (`0` allocations, `0` timers).
    #[must_use]
    pub fn new() -> Self {
        Self {
            manifest: FeatureManifest {
                id: FeatureId("deskr.cursors".to_owned()),
                motion: SpringParams::default(),
                direction: LayoutDirection::Ltr,
            },
            state: FeatureState::Disabled,
            applied_sig: None,
        }
    }

    /// Current feature lifecycle state.
    #[must_use]
    pub const fn state(&self) -> FeatureState {
        self.state
    }

    /// Synchronizes `cfg` to the OS cursor scheme, journaling original cursors BEFORE any write.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_and_apply(
        &mut self,
        cfg: &CursorConfig,
        safe_mode: bool,
        accent_rgb: u32,
        cursors_dir: &Path,
        mgr: &mut dyn CursorManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        self.sync_and_apply_for_app(
            cfg,
            safe_mode,
            accent_rgb,
            cursors_dir,
            None,
            mgr,
            journal_store,
            journal,
        )
    }

    /// Synchronizes `cfg` and opt-in `per_app_profiles` for `fg_exe`, avoiding redundant SPI writes.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_and_apply_for_app(
        &mut self,
        cfg: &CursorConfig,
        safe_mode: bool,
        accent_rgb: u32,
        cursors_dir: &Path,
        fg_exe: Option<&str>,
        mgr: &mut dyn CursorManager,
        journal_store: &dyn JournalStore,
        journal: &mut StateJournal,
    ) -> Result<bool, FeatureError> {
        if !cfg.enabled || safe_mode {
            let was_active = self.state != FeatureState::Disabled;
            self.state = FeatureState::Disabled;
            self.applied_sig = None;
            let restored = restore_journaled_cursors(mgr, journal_store, journal)?;
            return Ok(was_active || restored);
        }
        let want = resolve_pack_for_process(cfg, fg_exe);
        let effective_pack = if want != BUILTIN_VECTOR_PACK_ID
            && !cursors_dir.join(want).join("pack.toml").is_file()
        {
            cfg.active_pack.as_str()
        } else {
            want
        };
        let sig: AppliedCursorSig = (
            effective_pack.to_owned(),
            cfg.size_px,
            cfg.per_role_overrides.clone(),
            accent_rgb & 0x00FF_FFFF,
        );
        if self.applied_sig.as_ref() == Some(&sig) {
            return Ok(false);
        }
        let role_files =
            prepare_role_files_for_pack(effective_pack, cfg, cursors_dir, accent_rgb, mgr)?;
        ensure_cursor_baseline_journaled(mgr, journal_store, journal)?;
        let scheme_label = format!("deskr ({effective_pack})");
        mgr.apply_scheme(&scheme_label, cfg.size_px, &role_files)?;
        self.applied_sig = Some(sig);
        self.state = FeatureState::Enabled;
        Ok(true)
    }

    /// Clears cached signature when restoring defaults externally.
    pub fn reset_applied(&mut self) {
        self.state = FeatureState::Disabled;
        self.applied_sig = None;
    }
}

impl Feature for CursorEngine {
    fn manifest(&self) -> &FeatureManifest {
        &self.manifest
    }
    fn init(&mut self) -> Result<(), FeatureError> {
        Ok(())
    }
    fn enable(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Enabled;
        Ok(())
    }
    fn disable(&mut self) -> Result<(), FeatureError> {
        self.reset_applied();
        Ok(())
    }
    fn suspend(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Suspended;
        Ok(())
    }
    fn resume(&mut self) -> Result<(), FeatureError> {
        self.state = FeatureState::Enabled;
        Ok(())
    }
}

#[cfg(test)]
#[path = "cursor_engine_tests.rs"]
mod tests;
