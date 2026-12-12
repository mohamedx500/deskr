use std::fs;
use std::path::Path;

use deskr_core::sha256::sha256_hex;
use deskr_core::{CatalogDownloadPhase, OnlineAssetKind, OnlineCatalogEntry, StoragePaths};
use deskr_platform::{CatalogDownloader, PlatformError};

use super::{CatalogDownloadTracker, download_and_install_catalog_entry};

struct MockDownloader {
    payload: Vec<u8>,
}

impl CatalogDownloader for MockDownloader {
    fn download_to_file(
        &self,
        _https_url: &str,
        dest_path: &Path,
        max_bytes: usize,
        on_progress: &mut dyn FnMut(u64, u64),
    ) -> Result<u64, PlatformError> {
        if self.payload.len() > max_bytes {
            return Err(PlatformError::OperationFailed("exceeds max_bytes".into()));
        }
        fs::write(dest_path, &self.payload)
            .map_err(|e| PlatformError::OperationFailed(e.to_string()))?;
        let n = self.payload.len() as u64;
        on_progress(n, n);
        Ok(n)
    }
}

fn minimal_webp_vp8x(w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::from(*b"RIFF");
    b.extend_from_slice(&22u32.to_le_bytes());
    b.extend_from_slice(b"WEBPVP8X");
    b.extend_from_slice(&10u32.to_le_bytes());
    b.extend_from_slice(&[0u8; 4]);
    let (w1, h1) = (w - 1, h - 1);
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

#[test]
fn downloads_verifies_sha256_installs_wallpaper_and_rejects_tampered_bytes() {
    let root = std::env::temp_dir().join(format!("deskr_cat_dl_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let paths = StoragePaths::from_root(root.clone(), true);
    let good_bytes = minimal_webp_vp8x(3840, 2160);
    let digest = sha256_hex(&good_bytes);
    let entry = OnlineCatalogEntry {
        id: "test_alpine_4k".into(),
        kind: OnlineAssetKind::Wallpaper,
        title: "Test Alpine 4K".into(),
        category: "landscapes".into(),
        quality_tier: "4K".into(),
        download_url: "https://upload.wikimedia.org/wikipedia/commons/a/aa/Test.webp".into(),
        preview_url: "https://upload.wikimedia.org/wikipedia/commons/a/aa/Test_thumb.webp".into(),
        local_preview: None,
        file_name: "test_alpine_4k.webp".into(),
        file_size_bytes: good_bytes.len() as u64,
        sha256: digest,
        width: 3840,
        height: 2160,
        tone: "dark".into(),
        author: "Tester".into(),
        license: "CC0-1.0".into(),
        license_url: "https://creativecommons.org/publicdomain/zero/1.0/".into(),
        source_url: "https://commons.wikimedia.org/wiki/File:Test.webp".into(),
        attribution: String::new(),
        cursor_zip_prefix: None,
    };

    let tracker = CatalogDownloadTracker::default();
    let ok_dl = MockDownloader {
        payload: good_bytes,
    };
    let installed = download_and_install_catalog_entry(&entry, &paths, &ok_dl, &tracker)
        .expect("verified install");
    assert!(installed.is_file());
    assert_eq!(
        tracker.get("test_alpine_4k").map(|p| p.phase),
        Some(CatalogDownloadPhase::Completed)
    );

    let bad_dl = MockDownloader {
        payload: b"tampered-bytes".to_vec(),
    };
    assert!(download_and_install_catalog_entry(&entry, &paths, &bad_dl, &tracker).is_err());
    assert_eq!(
        tracker.get("test_alpine_4k").map(|p| p.phase),
        Some(CatalogDownloadPhase::Failed)
    );
    let _ = fs::remove_dir_all(&root);
}
