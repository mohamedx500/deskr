#![forbid(unsafe_code)]
//! Windows integration test for `M2.4`: `.deskrtheme` bundle export/import/apply/revert and isolated `HKCU` user-mode personalization restore.

#[cfg(windows)]
mod windows_tests {
    use std::fs;
    use std::path::Path;

    use deskr_core::{
        Config, DesktopDocument, PersonalizationConfig, StateJournal, TaskbarAlignment, ThemeMode,
    };
    use deskr_features::theme_engine::{
        ThemeEngine, apply_theme_by_id, export_deskrtheme_file, import_deskrtheme_file,
        revert_last_theme,
    };
    use deskr_platform::PersonalizationManager;
    use deskr_platform_windows::journal_store::WindowsJournalStore;
    use deskr_platform_windows::personalization_manager::WindowsPersonalizationManager;

    fn verify_bundle_roundtrip(dir: &Path) -> anyhow::Result<()> {
        let themes_dir = dir.join("themes");
        let mut cfg = Config::default();
        cfg.appearance.theme_mode = ThemeMode::Light;
        let mut doc = DesktopDocument::new(4);

        let applied = apply_theme_by_id("slate_dark", &mut cfg, &mut doc, &themes_dir)?;
        assert_eq!(applied.id, "slate_dark");
        let archive = export_deskrtheme_file(&cfg, &themes_dir, None)?;
        assert!(archive.is_file());
        let imported = import_deskrtheme_file(&archive, &dir.join("themes2"))?;
        assert_eq!(imported.id, "slate_dark");
        assert!(revert_last_theme(&mut cfg, &mut doc, &themes_dir)?);
        assert_eq!(cfg.appearance.theme_mode, ThemeMode::Light);
        Ok(())
    }

    #[test]
    fn deskrtheme_bundle_and_isolated_windows_personalization_restore_roundtrip()
    -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("deskr_m2_4_win_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        verify_bundle_roundtrip(&dir)?;

        let subkey = format!(r"Software\deskr_test_pers_it_{}", std::process::id());
        let mut mgr = WindowsPersonalizationManager::with_test_subkey(&subkey);
        let jstore = WindowsJournalStore::new(dir.join("journal.json"));
        let mut journal = StateJournal::new(1, std::process::id(), 1_700_000_000);
        let mut eng = ThemeEngine::new();

        let mut pcfg = PersonalizationConfig {
            enabled: true,
            taskbar_alignment: Some(TaskbarAlignment::Left),
            taskbar_auto_hide: Some(true),
            taskbar_transparency: Some(false),
            desktop_icon_size_px: Some(32),
            desktop_icon_spacing_px: Some(96),
            ..PersonalizationConfig::default()
        };
        assert!(eng.sync_personalization(&pcfg, false, &mut mgr, &jstore, &mut journal)?);
        let snap = mgr.capture_snapshot()?;
        assert_eq!(snap.original_taskbar_al, Some(0));
        assert_eq!(snap.original_auto_hide, Some(true));
        assert_eq!(snap.original_transparency, Some(0));
        assert_eq!(snap.original_icon_size, Some(32));
        assert_eq!(snap.original_icon_spacing.as_deref(), Some("-1440"));

        pcfg.enabled = false;
        assert!(eng.sync_personalization(&pcfg, false, &mut mgr, &jstore, &mut journal)?);
        let restored = mgr.capture_snapshot()?;
        assert_eq!(restored.original_taskbar_al, None);
        assert_eq!(restored.original_auto_hide, None);
        assert_eq!(restored.original_icon_size, None);
        assert_eq!(restored.original_icon_spacing, None);
        mgr.cleanup_test_subkey();

        verify_restore_defaults_cli_clears_tracked_personalization_journal(&dir)?;
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    fn verify_restore_defaults_cli_clears_tracked_personalization_journal(
        dir: &Path,
    ) -> anyhow::Result<()> {
        let j_path = dir.join("journal_pers_cli.json");
        let mut j = StateJournal::new(99, 1234, 1_700_000_000);
        j.personalization = Some(deskr_core::PersonalizationSnapshot {
            modified_fields_tracked: true,
            modified_by_deskr: true,
            ..Default::default()
        });
        j.save_atomic(&j_path)?;
        let status = std::process::Command::new(env!("CARGO_BIN_EXE_deskr"))
            .args(["--restore-defaults", "--journal", &j_path.to_string_lossy()])
            .env("DESKR_DATA_DIR", dir)
            .status()?;
        assert!(status.success());
        let healed = StateJournal::load(&j_path)?
            .ok_or_else(|| anyhow::anyhow!("missing healed journal"))?;
        assert!(healed.clean_exit && !healed.needs_recovery());
        Ok(())
    }
}
