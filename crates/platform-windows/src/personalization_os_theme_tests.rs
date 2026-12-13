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
    mgr.apply_personalization(&cfg)
        .expect("apply personalization");

    let after = mgr.capture_snapshot().expect("capture mutated");
    assert_eq!(after.original_apps_light_theme, Some(0));
    assert_eq!(after.original_system_light_theme, Some(0));
    assert_eq!(after.original_dwm_accent_color, Some(0xFFF8_BD38));
    assert_eq!(
        after.original_accent_palette.as_ref().map(Vec::len),
        Some(32)
    );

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

fn write_solid_dark_bmp(path: &std::path::Path) {
    let (w, h): (u32, u32) = (16, 16);
    let img_bytes = w * h * 3;
    let file_size = 54 + img_bytes;
    let mut buf = Vec::with_capacity(file_size as usize);
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&file_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&w.to_le_bytes());
    buf.extend_from_slice(&h.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&24u16.to_le_bytes());
    buf.extend_from_slice(&[0u8; 24]);
    for _ in 0..(w * h) {
        buf.extend_from_slice(&[92, 46, 22]); // dark cobalt BGR
    }
    std::fs::write(path, buf).expect("write test bmp");
}

fn is_missing_webp_codec_err(err: &deskr_platform::PlatformError) -> bool {
    let msg = err.to_string();
    msg.contains("0x88982F8B") || msg.contains("0x88982F50")
}

#[test]
fn live_wallpaper_wic_accent_extraction_succeeds() {
    let mgr = WindowsPersonalizationManager::new();
    let bmp = std::env::temp_dir().join(format!("deskr_wic_accent_{}.bmp", std::process::id()));
    write_solid_dark_bmp(&bmp);
    let bmp_ex = mgr
        .extract_wallpaper_theme(&bmp)
        .expect("extract OKLab accent from native WIC BMP");
    let _ = std::fs::remove_file(&bmp);
    assert!(bmp_ex.is_dark);
    assert_eq!(bmp_ex.palette_stops.len(), 8);

    let wp = deskr_core::resolve_bundled_assets_dir()
        .expect("bundled assets")
        .join("wallpapers")
        .join("kiruna_arctic_aurora.webp");
    if wp.is_file() {
        match mgr.extract_wallpaper_theme(&wp) {
            Ok(ex) => {
                assert!(ex.is_dark);
                assert_eq!(ex.palette_stops.len(), 8);
            }
            // Windows Server CI runners omit the optional Microsoft Store WebP WIC codec.
            Err(err) if is_missing_webp_codec_err(&err) => {}
            Err(err) => panic!("extract OKLab accent from WebP failed unexpectedly: {err}"),
        }
    }
}
