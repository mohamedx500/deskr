use deskr_core::{
    DesktopIconStyleConfig, DesktopIconStylePreset, PersonalizationConfig, StartMenuStylePreset,
    TaskbarStylePreset, ThemeMode,
};
use deskr_platform::PersonalizationManager;

use crate::personalization_manager::WindowsPersonalizationManager;

#[test]
fn isolated_registry_roundtrips_os_theme_dwm_accent_and_32byte_accent_palette() {
    let subkey = format!(r"Software\deskr_test_os_theme_{}", std::process::id());
    let mut mgr = WindowsPersonalizationManager::with_test_subkey(&subkey);
    mgr.cleanup_test_subkey();

    let mut snap = mgr.capture_snapshot().expect("capture baseline");
    assert_eq!(snap.original_apps_light_theme, None);
    assert_eq!(snap.original_accent_palette, None);

    let cfg = PersonalizationConfig {
        enabled: true,
        os_theme_mode: Some(ThemeMode::Dark),
        os_accent_rgb: Some(0x38BDF8),
        taskbar_style: TaskbarStylePreset::DockLike,
        start_menu_style: StartMenuStylePreset::Everblush,
        desktop_icon_style: DesktopIconStyleConfig::defaults_for_preset(
            DesktopIconStylePreset::AppleStyle,
        ),
        ..PersonalizationConfig::default()
    };
    assert!(cfg.validate().is_ok());
    assert!(cfg.wants_deskr_taskbar_surface());
    assert!(cfg.wants_deskr_start_menu());
    mgr.apply_personalization(&cfg).expect("apply personalization");

    let after = mgr.capture_snapshot().expect("capture mutated");
    assert_eq!(after.original_apps_light_theme, Some(0));
    assert_eq!(after.original_system_light_theme, Some(0));
    assert_eq!(after.original_dwm_accent_color, Some(0xFFF8_BD38));
    assert_eq!(after.original_accent_palette.as_ref().map(Vec::len), Some(32));

    snap.modified_fields_tracked = true;
    snap.modified_os_theme = true;
    snap.modified_os_accent = true;
    snap.modified_taskbar_hidden = true;
    snap.modified_by_deskr = true;
    mgr.restore_snapshot(&snap).expect("restore baseline");

    let restored = mgr.capture_snapshot().expect("capture restored");
    assert_eq!(restored.original_apps_light_theme, None);
    assert_eq!(restored.original_dwm_accent_color, None);
    assert_eq!(restored.original_accent_palette, None);
    mgr.cleanup_test_subkey();
}

#[test]
fn live_wallpaper_wic_accent_extraction_and_taskbar_status_probe_succeed() {
    let st = crate::taskbar_shell_data::read_live_taskbar_status();
    assert!(!st.time_text.is_empty());
    assert!(!st.date_text.is_empty());
    assert!(!st.input_lang.is_empty());

    let wp = deskr_core::resolve_bundled_assets_dir()
        .expect("bundled assets")
        .join("wallpapers")
        .join("kiruna_arctic_aurora.webp");
    if wp.is_file() {
        let mgr = WindowsPersonalizationManager::new();
        let ex = mgr.extract_wallpaper_theme(&wp).expect("extract OKLab accent");
        assert!(ex.is_dark);
        assert_eq!(ex.palette_stops.len(), 8);
    }
}
