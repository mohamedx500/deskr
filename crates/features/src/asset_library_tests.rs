use std::fs;

use deskr_core::{
    BUILTIN_VECTOR_PACK_ID, CursorRole, STARTER_CURSOR_MANIFEST_SHA256,
    STARTER_THEME_MANIFEST_SHA256, STARTER_WALLPAPER_MANIFEST_SHA256, resolve_bundled_assets_dir,
    validate_cursor_bytes,
};

use crate::asset_library::{
    curated_theme_library, discover_cursor_pack_library, discover_cursor_pack_manifests,
    discover_wallpaper_library, discover_wallpaper_library_in, resolve_cursor_pack_dir,
    resolve_theme_wallpaper_path,
};
use crate::asset_library_live::{discover_live_wallpaper_library, discover_online_catalog};
use crate::asset_library_verify::{load_manifest_cursor_packs, load_manifest_wallpapers};

fn verify_starter_cursor_packs() {
    let empty = std::env::temp_dir().join("deskr_empty_user_cursors_v2");
    let packs = discover_cursor_pack_library(&empty);
    assert_eq!(
        packs.len(),
        12,
        "expected 12 open-source cursor packs, got {}",
        packs.len()
    );
    assert!(
        packs
            .iter()
            .all(|p| p.manifest.id != BUILTIN_VECTOR_PACK_ID),
        "procedural deskr_vector must not appear in gallery"
    );
    for item in &packs {
        assert!(matches!(item.manifest.license.as_str(), "MIT" | "GPL-3.0"));
        assert!(item.pack_dir.join("LICENSE").is_file());
        assert!(item.preview_path.as_ref().is_some_and(|p| p.is_file()));
        let pdir = resolve_cursor_pack_dir(&item.manifest.id, &empty).expect("resolve pack");
        for role in CursorRole::ALL {
            let rel = item.manifest.roles.get(role.key_name()).expect("role");
            let raw = fs::read(pdir.join(rel)).expect("read cursor");
            validate_cursor_bytes(&raw).expect("valid .cur/.ani");
        }
    }
}

fn verify_starter_wallpapers_and_themes() {
    let walls = discover_wallpaper_library();
    assert_eq!(
        walls.len(),
        24,
        "expected 24 CC0 WebP wallpapers, got {}",
        walls.len()
    );
    assert!(
        walls
            .iter()
            .all(|w| w.license == "CC0-1.0" && w.thumb_path.as_ref().is_some_and(|t| t.is_file()))
    );
    assert!(walls.iter().any(|w| w.night_pair_path.is_some()));
    let live = discover_live_wallpaper_library();
    assert_eq!(
        live.len(),
        8,
        "expected 8 live wallpapers, got {}",
        live.len()
    );
    assert!(live.iter().all(|l| {
        l.video_path.is_file()
            && l.poster_path.as_ref().is_some_and(|p| p.is_file())
            && l.thumb_path.as_ref().is_some_and(|p| p.is_file())
    }));
    let online = discover_online_catalog();
    assert_eq!(
        online.len(),
        121,
        "expected 121 online catalog entries, got {}",
        online.len()
    );
    assert!(
        online
            .iter()
            .all(|o| o.local_preview_path.as_ref().is_some_and(|p| p.is_file()))
    );
    let themes = curated_theme_library();
    assert_eq!(themes.len(), 8);
    for t in &themes {
        assert!(t.thumb_path.as_ref().is_some_and(|p| p.is_file()));
        assert!(!t.manifest.preview_entry.ends_with(".svg"));
        assert!(resolve_theme_wallpaper_path(&t.manifest, None).is_some());
    }
}

#[test]
fn verified_starter_assets_pass_manifest_pins_licenses_and_binary_validation() {
    verify_starter_cursor_packs();
    verify_starter_wallpapers_and_themes();
}

#[test]
fn tampered_manifest_pin_and_corrupt_user_assets_are_rejected_without_panic() {
    let assets = resolve_bundled_assets_dir().expect("bundled assets");
    let wrong_pin = "ff".repeat(32);
    assert!(
        load_manifest_wallpapers(&assets.join("wallpapers"), Some(&wrong_pin), false).is_empty()
    );
    assert!(
        load_manifest_cursor_packs(&assets.join("cursors"), Some(&wrong_pin), false).is_empty()
    );
    assert_ne!(STARTER_WALLPAPER_MANIFEST_SHA256, wrong_pin);
    assert_ne!(STARTER_CURSOR_MANIFEST_SHA256, wrong_pin);
    assert_ne!(STARTER_THEME_MANIFEST_SHA256, wrong_pin);

    let dir = std::env::temp_dir().join(format!("deskr_corrupt_assets_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    fs::write(dir.join("corrupt.webp"), b"RIFF\x00\x00\x00\x00WEBPGARBAGE").expect("write");
    fs::write(dir.join("bad.png"), b"not a real png").expect("write");
    let loaded = discover_wallpaper_library_in(&dir);
    assert!(loaded.is_empty(), "corrupt images must be skipped cleanly");
    assert!(!discover_cursor_pack_manifests(&dir).is_empty());
    let _ = fs::remove_dir_all(&dir);
}
