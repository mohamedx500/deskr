use std::cell::RefCell;

use deskr_core::{BoxPlacement, PersonalizationSnapshot, TaskbarAlignment, ThemeMode};
use deskr_platform::PlatformError;

use super::*;

struct MemJournal(RefCell<Option<StateJournal>>);
impl JournalStore for MemJournal {
    fn load(&self) -> Result<Option<StateJournal>, PlatformError> {
        Ok(self.0.borrow().clone())
    }
    fn save(&self, j: &StateJournal) -> Result<(), PlatformError> {
        *self.0.borrow_mut() = Some(j.clone());
        Ok(())
    }
    fn mark_clean(&self) -> Result<(), PlatformError> {
        Ok(())
    }
    fn restore_defaults(&self) -> Result<(), PlatformError> {
        Ok(())
    }
}

#[derive(Default)]
struct FakePersMgr {
    applied: usize,
    restored: usize,
}

impl PersonalizationManager for FakePersMgr {
    fn capture_snapshot(&self) -> Result<PersonalizationSnapshot, PlatformError> {
        Ok(PersonalizationSnapshot {
            original_taskbar_al: Some(1),
            original_auto_hide: Some(false),
            original_transparency: Some(1),
            original_icon_size: Some(48),
            modified_by_deskr: false,
            ..PersonalizationSnapshot::default()
        })
    }
    fn apply_personalization(&mut self, _: &PersonalizationConfig) -> Result<(), PlatformError> {
        self.applied += 1;
        Ok(())
    }
    fn restore_snapshot(&mut self, _: &PersonalizationSnapshot) -> Result<(), PlatformError> {
        self.restored += 1;
        Ok(())
    }
}

#[test]
fn theme_apply_export_import_one_click_revert_and_personalization_journal_roundtrip() {
    let dir = std::env::temp_dir().join(format!("deskr_theme_eng_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let themes_dir = dir.join("themes");

    let mut cfg = Config::default();
    cfg.appearance.theme_mode = ThemeMode::Light;
    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Work", "Main", BoxPlacement::default())
        .expect("box");

    // 1. Apply slate_dark in one click -> updates config & box appearance and records revert snapshot
    let applied = apply_theme_by_id("slate_dark", &mut cfg, &mut doc, &themes_dir).expect("apply");
    assert_eq!(applied.id, "slate_dark");
    assert_eq!(cfg.appearance.theme_mode, ThemeMode::Dark);
    assert!(cfg.cursors.enabled);
    assert!(can_revert_theme(&themes_dir));
    assert!((doc.state().boxes[0].opacity - 0.86).abs() < 1e-4);

    // 2. Export .deskrtheme and re-import into a second directory
    let exported = export_deskrtheme_file(&cfg, &themes_dir, None).expect("export .deskrtheme");
    let dst_themes = dir.join("themes_imported");
    let imported = import_deskrtheme_file(&exported, &dst_themes).expect("import .deskrtheme");
    assert_eq!(imported.id, "slate_dark");
    let _ = box_id;

    // 3. One-click Revert restores original Light mode & disables cursors
    assert!(revert_last_theme(&mut cfg, &mut doc, &themes_dir).expect("revert"));
    assert_eq!(cfg.appearance.theme_mode, ThemeMode::Light);
    assert!(!cfg.cursors.enabled);
    assert!(!can_revert_theme(&themes_dir));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn personalization_journal_and_per_box_revert_roundtrip() {
    let dir = std::env::temp_dir().join(format!("deskr_theme_pers_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let themes_dir = dir.join("themes");
    let mut cfg = Config::default();
    let mut doc = DesktopDocument::new(4);
    let (box_id, _) = doc
        .create_box("Work", "Main", BoxPlacement::default())
        .expect("box");
    let mut eng = ThemeEngine::new();
    let mut pmgr = FakePersMgr::default();
    let jstore = MemJournal(RefCell::new(None));
    let mut journal = StateJournal::new(1, 88, 200);
    let mut pcfg = PersonalizationConfig {
        enabled: true,
        taskbar_alignment: Some(TaskbarAlignment::Left),
        ..PersonalizationConfig::default()
    };
    assert!(
        eng.sync_personalization(&pcfg, false, &mut pmgr, &jstore, &mut journal)
            .expect("p1")
    );
    assert!(journal.needs_recovery() && pmgr.applied == 1);
    pcfg.enabled = false;
    assert!(
        eng.sync_personalization(&pcfg, false, &mut pmgr, &jstore, &mut journal)
            .expect("p2")
    );
    assert!(!journal.needs_recovery() && pmgr.restored == 1);
    let custom_app = deskr_core::BoxAppearance {
        color_rgb: Some(0x112233),
        ..deskr_core::BoxAppearance::default()
    };
    let _ = doc.update_box_appearance(box_id, custom_app);
    assert!(!cfg.themes.personalization.enabled);
    let _ = apply_theme_by_id("slate_dark", &mut cfg, &mut doc, &themes_dir).expect("apply2");
    assert_eq!(doc.state().boxes[0].color_rgb, None);
    assert!(revert_last_theme(&mut cfg, &mut doc, &themes_dir).expect("rev2"));
    assert_eq!(doc.state().boxes[0].color_rgb, Some(0x112233));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn xaml_only_taskbar_and_start_tweaks_do_not_trigger_os_registry_broadcasts() {
    let mut eng = ThemeEngine::new();
    let mut pmgr = FakePersMgr::default();
    let jstore = MemJournal(RefCell::new(None));
    let mut journal = StateJournal::new(1, 99, 200);
    let mut pcfg = PersonalizationConfig {
        enabled: true,
        taskbar_style: deskr_core::TaskbarStylePreset::AcrylicBlack,
        taskbar_opacity_pct: 80,
        taskbar_tint_rgb: Some(0x1D4ED8),
        ..PersonalizationConfig::default()
    };
    assert!(
        !eng.sync_personalization(&pcfg, false, &mut pmgr, &jstore, &mut journal)
            .expect("t1")
    );
    assert_eq!(pmgr.applied, 0);

    pcfg.taskbar_style = deskr_core::TaskbarStylePreset::Bubbles;
    pcfg.taskbar_opacity_pct = 62;
    assert!(
        !eng.sync_personalization(&pcfg, false, &mut pmgr, &jstore, &mut journal)
            .expect("t2")
    );
    assert_eq!(pmgr.applied, 0);

    // Changing an actual OS registry field (`taskbar_alignment`) applies ONCE and skips subsequent XAML tweaks.
    pcfg.taskbar_alignment = Some(TaskbarAlignment::Left);
    assert!(
        eng.sync_personalization(&pcfg, false, &mut pmgr, &jstore, &mut journal)
            .expect("t3")
    );
    assert_eq!(pmgr.applied, 1);

    pcfg.taskbar_style = deskr_core::TaskbarStylePreset::Squircle;
    assert!(
        !eng.sync_personalization(&pcfg, false, &mut pmgr, &jstore, &mut journal)
            .expect("t4")
    );
    assert_eq!(pmgr.applied, 1);
}
