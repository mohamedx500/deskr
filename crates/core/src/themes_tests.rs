use std::collections::BTreeMap;

use super::*;
use crate::journal::StateJournal;
use crate::zip_store::{read_stored_zip, write_stored_zip};

#[test]
fn builtin_themes_pack_and_unpack_valid_deskrtheme_zip_with_crc() {
    for manifest in builtin_theme_manifests() {
        let mut files = BTreeMap::new();
        files.insert(
            manifest.preview_entry.clone(),
            generate_theme_preview_svg(&manifest),
        );
        let bundle = DeskrThemeBundle {
            manifest: manifest.clone(),
            files,
        };
        let zip_bytes = bundle.to_zip_bytes().expect("pack .deskrtheme");
        assert!(zip_bytes.starts_with(b"PK\x03\x04"));
        let unpacked = DeskrThemeBundle::from_zip_bytes(&zip_bytes).expect("unpack .deskrtheme");
        assert_eq!(unpacked, bundle);

        // Corrupting a payload byte triggers CRC-32 rejection
        let mut tampered = zip_bytes.clone();
        let mid = tampered.len() / 2;
        tampered[mid] ^= 0xFF;
        assert!(DeskrThemeBundle::from_zip_bytes(&tampered).is_err());
    }
}

#[test]
fn zip_rejects_traversal_paths_and_journal_tracks_personalization_recovery() {
    let mut bad = BTreeMap::new();
    bad.insert("../evil.toml".to_owned(), b"x".to_vec());
    assert!(write_stored_zip(&bad).is_err());
    assert!(read_stored_zip(b"not_a_zip").is_err());
    fuzz_parse_deskrtheme(b"PK\x05\x06\x00\x00\x00\x00\x01\x00\x01\x00");

    let mut journal = StateJournal::new(1, 55, 1000);
    journal.personalization = Some(PersonalizationSnapshot {
        original_taskbar_al: Some(1),
        modified_by_deskr: true,
        ..PersonalizationSnapshot::default()
    });
    assert!(journal.needs_recovery());

    let p = PersonalizationConfig {
        desktop_icon_spacing_px: Some(30),
        ..PersonalizationConfig::default()
    };
    assert!(p.validate().is_err());
}
