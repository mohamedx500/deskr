#![forbid(unsafe_code)]
//! Windows integration test for `M2.3`: `--worker` SVG rasterization, `LoadCursorFromFileW`, isolated `HKCU` scheme apply/restore, and opt-in overlay lifecycle.

#[cfg(windows)]
mod windows_tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use deskr_core::{
        CursorConfig, CursorRasterEntry, CursorRasterJobSpec, CursorRole, StateJournal,
        builtin_vector_svg_for_role, validate_cursor_bytes,
    };
    use deskr_features::cursor_engine::CursorEngine;
    use deskr_platform::CursorManager;
    use deskr_platform_windows::cursor_manager::WindowsCursorManager;
    use deskr_platform_windows::cursor_overlay::WindowsCursorOverlay;
    use deskr_platform_windows::journal_store::WindowsJournalStore;

    fn run_worker_svg_fixture(dir: &Path) -> anyhow::Result<PathBuf> {
        let svg_path = dir.join("arrow.svg");
        let cur_path = dir.join("arrow.cur");
        let manifest_path = dir.join("job.json");
        fs::write(
            &svg_path,
            builtin_vector_svg_for_role(CursorRole::Arrow, 0x0078D4),
        )?;
        let spec = CursorRasterJobSpec {
            sizes_px: vec![32, 48, 64],
            entries: vec![CursorRasterEntry {
                svg_path,
                out_cur_path: cur_path.clone(),
                hotspot_norm: (0.125, 0.1),
            }],
        };
        fs::write(&manifest_path, spec.to_json_string()?)?;
        let deskr_exe = PathBuf::from(env!("CARGO_BIN_EXE_deskr"));
        let status = Command::new(&deskr_exe)
            .args([
                "--worker",
                "--job",
                &format!("cursor-svg:{}", manifest_path.display()),
            ])
            .status()?;
        assert!(status.success(), "--worker cursor-svg failed: {status}");
        let cur_bytes = fs::read(&cur_path)?;
        assert_eq!(validate_cursor_bytes(&cur_bytes)?.frame_count, 3);
        Ok(cur_path)
    }

    #[test]
    fn worker_svg_rasterizer_win32_loadcursor_and_isolated_registry_restore_roundtrip()
    -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("deskr_m2_3_win_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        let cur_path = run_worker_svg_fixture(&dir)?;

        let subkey = format!(r"Software\deskr_test_cursors_it_{}", std::process::id());
        let mut mgr = WindowsCursorManager::with_test_subkey(&subkey);
        let jstore = WindowsJournalStore::new(dir.join("journal.json"));
        let mut journal = StateJournal::new(1, std::process::id(), 1_700_000_000);
        let mut engine = CursorEngine::new();
        let cursors_dir = dir.join("cursors");

        let mut cfg = CursorConfig {
            enabled: true,
            size_px: 48,
            ..CursorConfig::default()
        };
        let cur_str = cur_path.to_string_lossy().into_owned();
        for role in CursorRole::ALL {
            cfg.per_role_overrides
                .insert(role.key_name().into(), cur_str.clone());
        }
        let ok = engine.sync_and_apply(
            &cfg,
            false,
            0x0078D4,
            &cursors_dir,
            &mut mgr,
            &jstore,
            &mut journal,
        )?;
        assert!(ok && mgr.capture_snapshot()?.cursor_base_size == Some(48));

        verify_corrupt_rejection_and_restore(
            &dir,
            &cur_str,
            &mut cfg,
            &mut engine,
            &cursors_dir,
            &mut mgr,
            &jstore,
            &mut journal,
        )?;
        mgr.cleanup_test_subkey();
        let ov = WindowsCursorOverlay::create(true, false, 0x0078D4)?;
        ov.configure(false, false, 0x0078D4);
        drop(ov);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn verify_corrupt_rejection_and_restore(
        dir: &Path,
        cur_str: &str,
        cfg: &mut CursorConfig,
        engine: &mut CursorEngine,
        cursors_dir: &Path,
        mgr: &mut WindowsCursorManager,
        jstore: &WindowsJournalStore,
        journal: &mut StateJournal,
    ) -> anyhow::Result<()> {
        let bad_cur = dir.join("corrupt.cur");
        fs::write(&bad_cur, b"not_a_cursor")?;
        cfg.per_role_overrides
            .insert("arrow".into(), bad_cur.to_string_lossy().into_owned());
        assert!(
            engine
                .sync_and_apply(cfg, false, 0x0078D4, cursors_dir, mgr, jstore, journal)
                .is_err()
        );
        assert_eq!(
            mgr.capture_snapshot()?
                .role_paths
                .get("Arrow")
                .and_then(Option::as_deref),
            Some(cur_str)
        );
        cfg.enabled = false;
        assert!(engine.sync_and_apply(cfg, false, 0x0078D4, cursors_dir, mgr, jstore, journal)?);
        assert_eq!(mgr.capture_snapshot()?.role_paths.get("Arrow"), Some(&None));
        Ok(())
    }
}
