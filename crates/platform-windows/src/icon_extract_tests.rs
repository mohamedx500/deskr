use std::path::{Path, PathBuf};

use super::*;

struct TempTestDir(PathBuf);

impl TempTestDir {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("{prefix}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        for _ in 0..10 {
            if !self.0.exists() || std::fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn normalize_bgra_handles_zero_alpha_straight_and_premul() {
    let mut zero_alpha = vec![10, 20, 30, 0, 0, 0, 0, 0];
    normalize_bgra_premul(&mut zero_alpha);
    assert_eq!(zero_alpha, vec![10, 20, 30, 255, 0, 0, 0, 255]);

    let mut straight = vec![255, 128, 0, 128];
    normalize_bgra_premul(&mut straight);
    assert_eq!(straight, vec![128, 64, 0, 128]);

    let mut premul = vec![64, 32, 0, 128];
    normalize_bgra_premul(&mut premul);
    assert_eq!(premul, vec![64, 32, 0, 128]);
}

#[test]
fn nonsquare_thumbnail_is_centered_on_transparent_square_canvas() {
    let thumb = DecodedBitmap {
        width: 24,
        height: 48,
        pixels: vec![200u8; 24 * 48 * 4],
        is_thumbnail: true,
    };
    let padded = pad_nonsquare_thumbnail_to_square(thumb, 48);
    assert_eq!((padded.width, padded.height), (48, 48));
    assert!(padded.is_valid_premultiplied());
    // Left gutter (x=0..12) is transparent; center pixel (x=24, y=24) retains thumbnail data.
    assert_eq!(&padded.pixels[0..4], &[0, 0, 0, 0]);
    let center = (24 * 48 + 24) * 4;
    assert_eq!(&padded.pixels[center..center + 4], &[200, 200, 200, 200]);
}

#[test]
fn extract_icon_rejects_empty_path() {
    let provider = WindowsIconProvider;
    let res = provider.extract_icon(&IconRequest {
        path: PathBuf::new(),
        source_hint: None,
        target_px: 48,
        kind: IconRequestKind::IconOrThumbnail,
        crop_square: false,
    });
    assert!(matches!(res, Err(PlatformError::OperationFailed(_))));
}

#[test]
fn extracts_real_windows_icons_and_tracks_file_id_across_rename() {
    let dir = TempTestDir::new("deskr_icon_test");
    let txt = dir.path().join("sample.txt");
    let url = dir.path().join("site.url");
    let lnk = dir.path().join("note.lnk");
    assert!(std::fs::write(&txt, "hello").is_ok());
    assert!(std::fs::write(&url, "[InternetShortcut]\r\nURL=https://example.com\r\n").is_ok());
    assert!(create_shell_shortcut(Path::new(r"C:\Windows\notepad.exe"), &lnk).is_ok());

    let provider = WindowsIconProvider;
    let key1 = provider.resolve_source_key(&txt);
    let renamed = dir.path().join("renamed.txt");
    assert!(std::fs::rename(&txt, &renamed).is_ok());
    let key2 = provider.resolve_source_key(&renamed);
    assert_eq!(key1, key2);

    for target in [
        &renamed,
        &url,
        &lnk,
        dir.path(),
        Path::new(r"C:\Windows\notepad.exe"),
    ] {
        let bmp = match provider.extract_icon(&IconRequest {
            path: target.to_path_buf(),
            source_hint: None,
            target_px: 48,
            kind: IconRequestKind::IconOrThumbnail,
            crop_square: false,
        }) {
            Ok(b) => b,
            Err(err) => panic!("extract_icon({}) failed: {err}", target.display()),
        };
        assert!(bmp.width > 0 && bmp.height > 0);
        assert!(bmp.is_valid_premultiplied());
        assert!(bmp.pixels.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    }
}
