//! Isolated `%TEMP%` 60-item shell corpus generator for Spike S3 (zero Desktop mutation).

use std::path::{Path, PathBuf};

use deskr_platform_windows::icon_extract::create_shell_shortcut;

/// Generated 60-item corpus plus dedicated paths for rename, Unicode, and `.exe` tests.
pub struct S3Corpus {
    pub root: PathBuf,
    pub items: Vec<PathBuf>,
    pub rename_target: PathBuf,
    pub unicode_file: PathBuf,
    pub drop_folder: PathBuf,
}

impl Drop for S3Corpus {
    fn drop(&mut self) {
        for _ in 0..10 {
            if !self.root.exists() || std::fs::remove_dir_all(&self.root).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

pub fn create_s3_corpus() -> Result<S3Corpus, String> {
    let root = std::env::temp_dir().join(format!("deskr_s3_spike_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).map_err(|e| format!("create temp root: {e}"))?;

    let drop_folder = root.join("shell_drop_target");
    std::fs::create_dir_all(&drop_folder).map_err(|e| format!("create drop_folder: {e}"))?;

    let unicode_file = root.join("مرحبا.txt");
    std::fs::write(&unicode_file, "deskr s3 unicode path").map_err(|e| e.to_string())?;

    let rename_target = root.join("rename_before.txt");
    std::fs::write(&rename_target, "file_id rename probe").map_err(|e| e.to_string())?;

    let mut items = Vec::with_capacity(60);
    items.push(PathBuf::from(r"C:\Windows\System32\notepad.exe"));
    items.push(PathBuf::from(r"C:\Windows\System32\cmd.exe"));

    let lnk = root.join("notepad_shortcut.lnk");
    create_shell_shortcut(Path::new(r"C:\Windows\System32\notepad.exe"), &lnk)
        .map_err(|e| e.to_string())?;
    items.push(lnk);

    let url = root.join("deskr_home.url");
    std::fs::write(&url, "[InternetShortcut]\r\nURL=https://example.org/\r\n")
        .map_err(|e| e.to_string())?;
    items.push(url);
    items.push(drop_folder.clone());
    items.push(unicode_file.clone());

    populate_54_items(&root, &mut items)?;

    Ok(S3Corpus {
        root,
        items,
        rename_target,
        unicode_file,
        drop_folder,
    })
}

fn populate_54_items(root: &Path, items: &mut Vec<PathBuf>) -> Result<(), String> {
    let bmp_bytes = build_32x32_bmp_bytes();
    let png_bytes = build_32x32_png_bytes();

    for idx in 0..54usize {
        let path = match idx % 5 {
            0 => {
                let p = root.join(format!("doc_{idx:02}.txt"));
                std::fs::write(&p, format!("text fixture {idx}")).map_err(|e| e.to_string())?;
                p
            }
            1 => {
                let p = root.join(format!("cfg_{idx:02}.json"));
                std::fs::write(&p, format!("{{\"tile\":{idx}}}")).map_err(|e| e.to_string())?;
                p
            }
            2 => {
                let p = root.join(format!("img_{idx:02}.png"));
                std::fs::write(&p, &png_bytes).map_err(|e| e.to_string())?;
                p
            }
            3 => {
                let p = root.join(format!("pic_{idx:02}.bmp"));
                std::fs::write(&p, &bmp_bytes).map_err(|e| e.to_string())?;
                p
            }
            _ => {
                let p = root.join(format!("folder_{idx:02}"));
                std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
                p
            }
        };
        items.push(path);
    }
    Ok(())
}

fn build_32x32_bmp_bytes() -> Vec<u8> {
    let w = 32u32;
    let h = 32u32;
    let px_bytes = w * h * 4;
    let mut out = Vec::with_capacity(54 + px_bytes as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(54 + px_bytes).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&px_bytes.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in 0..h {
        for x in 0..w {
            out.extend_from_slice(&[(x * 8) as u8, (y * 8) as u8, 200, 255]);
        }
    }
    out
}

fn build_32x32_png_bytes() -> Vec<u8> {
    let w = 32u32;
    let h = 32u32;
    let mut raw = Vec::with_capacity((1 + w as usize * 4) * h as usize);
    for y in 0..h {
        raw.push(0); // filter type None
        for x in 0..w {
            raw.extend_from_slice(&[212, (y * 7) as u8, (x * 7) as u8, 255]);
        }
    }
    let zlib = wrap_uncompressed_zlib(&raw);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA

    let mut png = Vec::new();
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

fn wrap_uncompressed_zlib(data: &[u8]) -> Vec<u8> {
    let len = data.len() as u16;
    let nlen = !len;
    let mut out = Vec::with_capacity(data.len() + 11);
    out.extend_from_slice(&[0x78, 0x01, 0x01]);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&nlen.to_le_bytes());
    out.extend_from_slice(data);
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    (s2 << 16) | s1
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}
