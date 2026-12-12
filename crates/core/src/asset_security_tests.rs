use std::collections::BTreeMap;
use std::fs;

use crate::asset_manifest::{
    AssetManifest, CatalogTrustState, SignedCatalogEnvelope, WallpaperManifestEntry,
    validate_wallpaper_entry, verify_pinned_manifest_bytes,
};
use crate::asset_security::{
    ImageFormatKind, inspect_image_header, validate_contained_path, validate_safe_asset_id,
    validate_safe_relative_path,
};
use crate::sha256::sha256_hex;
use crate::zip_store::{read_stored_zip, write_stored_zip};

fn make_png_header(w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::from(*b"\x89PNG\r\n\x1a\n");
    b.extend_from_slice(&13u32.to_be_bytes());
    b.extend_from_slice(b"IHDR");
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0]);
    b
}

fn make_webp_vp8x(w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::from(*b"RIFF");
    b.extend_from_slice(&22u32.to_le_bytes());
    b.extend_from_slice(b"WEBPVP8X");
    b.extend_from_slice(&10u32.to_le_bytes());
    b.extend_from_slice(&[0u8; 4]);
    let w1 = w - 1;
    let h1 = h - 1;
    b.extend_from_slice(&[
        (w1 & 0xFF) as u8,
        ((w1 >> 8) & 0xFF) as u8,
        ((w1 >> 16) & 0xFF) as u8,
    ]);
    b.extend_from_slice(&[
        (h1 & 0xFF) as u8,
        ((h1 >> 8) & 0xFF) as u8,
        ((h1 >> 16) & 0xFF) as u8,
    ]);
    b
}

fn make_jpeg_sof0(w: u16, h: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08];
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&[1, 1, 0x11, 0, 0xFF, 0xD9]);
    b
}

#[test]
fn rejects_traversal_device_names_and_trailing_dots() {
    for bad in [
        "",
        "../secret.txt",
        "a/../b.webp",
        "/etc/passwd",
        "C:/Windows/win.ini",
        "a\\b.webp",
        "dir/CON.png",
        "NUL",
        "COM1.cur",
        "LPT9.webp",
        "thumbs/foo.",
        "thumbs/bar ",
        "bad\0name.png",
    ] {
        assert!(
            validate_safe_relative_path(bad).is_err(),
            "must reject {bad:?}"
        );
    }
    assert!(validate_safe_relative_path("thumbs/abyfjorden_milky_way.webp").is_ok());
    assert!(validate_safe_asset_id("bibata_modern_classic").is_ok());
    assert!(validate_safe_asset_id("CON").is_err());
    assert!(validate_safe_asset_id("../evil").is_err());
}

#[test]
fn image_header_prevalidation_parses_formats_and_blocks_dimension_bombs() {
    let png = inspect_image_header(&make_png_header(2560, 1440)).expect("png");
    assert_eq!(png.format, ImageFormatKind::Png);
    assert_eq!((png.width, png.height), (2560, 1440));

    let webp = inspect_image_header(&make_webp_vp8x(3840, 2160)).expect("webp");
    assert_eq!(webp.format, ImageFormatKind::Webp);
    assert_eq!((webp.width, webp.height), (3840, 2160));

    let jpg = inspect_image_header(&make_jpeg_sof0(1920, 1080)).expect("jpeg");
    assert_eq!(jpg.format, ImageFormatKind::Jpeg);
    assert_eq!((jpg.width, jpg.height), (1920, 1080));

    // > 8192 edge bomb
    assert!(inspect_image_header(&make_png_header(16384, 16384)).is_err());
    assert!(inspect_image_header(&make_webp_vp8x(9000, 1000)).is_err());
    // > 64 MP bomb (8192 x 8192 = 67.1 MP > 64 MP)
    assert!(inspect_image_header(&make_png_header(8192, 8192)).is_err());
    // Malformed garbage
    assert!(inspect_image_header(b"not an image at all").is_err());
}

#[test]
fn zip_rejects_unix_symlinks_and_windows_device_names() {
    let mut entries = BTreeMap::new();
    entries.insert("ok.txt".to_owned(), b"hello".to_vec());
    let mut raw = write_stored_zip(&entries).expect("zip");
    assert!(read_stored_zip(&raw).is_ok());

    // Forge Unix symlink mode (0xA1FF << 16) in central directory external file attributes (offset +38..42).
    let cd_sig = 0x0201_4B50u32.to_le_bytes();
    let cd_pos = raw
        .windows(4)
        .position(|w| w == cd_sig)
        .expect("central dir");
    let symlink_attr = (0xA1FFu32 << 16).to_le_bytes();
    raw[cd_pos + 38..cd_pos + 42].copy_from_slice(&symlink_attr);
    assert!(read_stored_zip(&raw).is_err(), "symlink ZIP entry rejected");

    let mut bad = BTreeMap::new();
    bad.insert("cursors/CON.cur".to_owned(), b"x".to_vec());
    assert!(write_stored_zip(&bad).is_err());
}

#[test]
fn contained_path_and_manifest_pin_and_antidowngrade_work() {
    let root = std::env::temp_dir().join(format!("deskr_asset_sec_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("thumbs")).expect("mkdir");
    fs::write(root.join("thumbs/a.webp"), make_webp_vp8x(480, 270)).expect("write");
    assert!(validate_contained_path(&root, "thumbs/a.webp").is_ok());
    assert!(validate_contained_path(&root, "../escape.webp").is_err());

    let raw_manifest = br#"{"schema_version":1,"category":"wallpapers","catalog_version":2,"published_at_epoch":1764500000,"entries":[]}"#;
    let pin = sha256_hex(raw_manifest);
    assert!(verify_pinned_manifest_bytes(raw_manifest, &pin).is_ok());
    assert!(verify_pinned_manifest_bytes(b"tampered", &pin).is_err());

    let parsed =
        AssetManifest::<WallpaperManifestEntry>::parse_json_bytes(raw_manifest, "wallpapers")
            .expect("parse");
    assert_eq!(parsed.catalog_version, 2);

    let mut state = CatalogTrustState::default();
    assert!(state.record_accepted("wallpapers", 2, 1).is_ok());
    assert!(state.record_accepted("wallpapers", 1, 1).is_err());
    let state_path = root.join("trust_state.json");
    state.save_atomic(&state_path).expect("save trust");
    let reloaded = CatalogTrustState::load_from_path(&state_path).expect("reload");
    assert_eq!(reloaded.min_acceptable_version("wallpapers", 1), 2);

    let env = SignedCatalogEnvelope {
        schema_version: 1,
        key_id: "deskr-catalog-2026-p256".into(),
        category: "wallpapers".into(),
        catalog_version: 3,
        published_at_epoch: 1764500000,
        entries_sha256: pin,
        signature_p256_hex: "aa".repeat(64),
    };
    assert!(env.validate().is_ok());
    assert!(
        validate_wallpaper_entry(&WallpaperManifestEntry {
            id: "test_wall".into(),
            title: "Test".into(),
            file: "test.webp".into(),
            thumb: "thumbs/test.webp".into(),
            source_url: "https://commons.wikimedia.org/wiki/File:Test.jpg".into(),
            author: "Tester".into(),
            license: "CC0-1.0".into(),
            license_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
            attribution: String::new(),
            sha256: "ab".repeat(32),
            thumb_sha256: "cd".repeat(32),
            width: 2560,
            height: 1440,
            tone: "dark".into(),
            category: "nature".into(),
            quality_tier: "1440p".into(),
            pair_id: None,
        })
        .is_ok()
    );
    let _ = fs::remove_dir_all(&root);
}
