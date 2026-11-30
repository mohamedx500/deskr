//! Deterministic pure-Rust binary asset builders and format validators for `suite-visual-widgets`.

/// Computes standard IEEE 802.3 CRC-32 checksum.
pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Computes zlib Adler-32 checksum.
pub(crate) fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + u32::from(b)) % MOD_ADLER;
        s2 = (s2 + s1) % MOD_ADLER;
    }
    (s2 << 16) | s1
}

/// Builds a valid uncompressed 24-bit Windows `.bmp` image in memory.
pub(crate) fn build_bmp_24(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let row_bytes = width.saturating_mul(3);
    let stride = row_bytes.div_ceil(4).saturating_mul(4);
    let img_size = stride.saturating_mul(height);
    let file_size = 54u32.saturating_add(img_size);
    let mut out = Vec::with_capacity(file_size as usize);

    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&width.to_le_bytes());
    out.extend_from_slice(&height.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&img_size.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    let pad = (stride - row_bytes) as usize;
    for _ in 0..height {
        for _ in 0..width {
            out.extend_from_slice(&[rgb[2], rgb[1], rgb[0]]);
        }
        out.resize(out.len() + pad, 0);
    }
    out
}

/// Builds a valid uncompressed RGBA PNG (optionally with an opaque center subject cut-out).
pub(crate) fn build_rgba_png(width: u32, height: u32, subject_box: bool) -> Vec<u8> {
    let raw = build_png_scanlines(width, height, subject_box);
    encode_png_from_scanlines(width, height, 6, &raw)
}

fn build_png_scanlines(width: u32, height: u32, subject_box: bool) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    let x_lo = width / 4;
    let x_hi = width.saturating_sub(x_lo);
    let y_lo = height / 4;
    let y_hi = height.saturating_sub(y_lo);
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            let inside = !subject_box || (x >= x_lo && x < x_hi && y >= y_lo && y < y_hi);
            let alpha = if inside { 255 } else { 0 };
            raw.extend_from_slice(&[40, 120, 210, alpha]);
        }
    }
    raw
}

fn encode_png_from_scanlines(width: u32, height: u32, color_type: u8, raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, color_type, 0, 0, 0]);
    push_png_chunk(&mut out, *b"IHDR", &ihdr);

    let zlib = wrap_stored_zlib(raw);
    push_png_chunk(&mut out, *b"IDAT", &zlib);
    push_png_chunk(&mut out, *b"IEND", &[]);
    out
}

fn wrap_stored_zlib(raw: &[u8]) -> Vec<u8> {
    let mut zlib = Vec::with_capacity(raw.len() + 32);
    zlib.extend_from_slice(&[0x78, 0x01]);
    let chunks: Vec<&[u8]> = if raw.is_empty() {
        vec![&[]]
    } else {
        raw.chunks(65535).collect()
    };
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = u8::from(idx + 1 == chunks.len());
        let len = u16::try_from(chunk.len()).unwrap_or(u16::MAX);
        zlib.push(is_last);
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(raw).to_be_bytes());
    zlib
}

fn push_png_chunk(out: &mut Vec<u8>, tag: [u8; 4], payload: &[u8]) {
    let len = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(&tag);
    out.extend_from_slice(payload);
    let crc = crc32(&out[crc_start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Builds a valid minimal Windows `.cur` cursor binary.
pub(crate) fn build_cur_bytes(width: u8, height: u8, hot_x: u16, hot_y: u16) -> Vec<u8> {
    let w = u32::from(width.max(1));
    let h = u32::from(height.max(1));
    let xor_size = w * h * 4;
    let and_stride = w.div_ceil(32) * 4;
    let and_size = and_stride * h;
    let dib_size = 40 + xor_size + and_size;

    let mut out = Vec::with_capacity(22 + dib_size as usize);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&[width.max(1), height.max(1), 0, 0]);
    out.extend_from_slice(&hot_x.to_le_bytes());
    out.extend_from_slice(&hot_y.to_le_bytes());
    out.extend_from_slice(&dib_size.to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());

    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&w.to_le_bytes());
    out.extend_from_slice(&(h * 2).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(xor_size + and_size).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.resize(out.len() + (xor_size + and_size) as usize, 0xFF);
    out
}

/// Builds a valid minimal RIFF `ACON` animated `.ani` cursor container.
pub(crate) fn build_ani_bytes(frames: u32) -> Vec<u8> {
    let mut anih = Vec::with_capacity(36);
    for val in [36u32, frames, frames, 32, 32, 32, 1, 10, 1] {
        anih.extend_from_slice(&val.to_le_bytes());
    }
    let riff_size = 4 + 8 + anih.len() as u32;
    let mut out = Vec::with_capacity(8 + riff_size as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"ACON");
    out.extend_from_slice(b"anih");
    out.extend_from_slice(&(anih.len() as u32).to_le_bytes());
    out.extend_from_slice(&anih);
    out
}

/// Builds a malicious `.ani` RIFF container with integer-overflow `anih` counts.
pub(crate) fn build_corrupt_ani_overflow() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(b"ACON");
    out.extend_from_slice(b"anih");
    out.extend_from_slice(&12u32.to_le_bytes());
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    out
}

/// Builds a valid PKZIP stored-method archive for `.deskrtheme` bundles.
pub(crate) fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data) in entries {
        let offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let crc = crc32(data);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        push_zip_local(&mut out, name.as_bytes(), data, crc, size);
        push_zip_cd(&mut cd, name.as_bytes(), crc, size, offset);
    }
    let cd_offset = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let cd_size = u32::try_from(cd.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&cd);
    let count = u16::try_from(entries.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn push_zip_local(out: &mut Vec<u8>, name: &[u8], data: &[u8], crc: u32, size: u32) {
    let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&name_len.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name);
    out.extend_from_slice(data);
}

fn push_zip_cd(cd: &mut Vec<u8>, name: &[u8], crc: u32, size: u32, offset: u32) {
    let name_len = u16::try_from(name.len()).unwrap_or(u16::MAX);
    cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&20u16.to_le_bytes());
    cd.extend_from_slice(&[0u8; 8]);
    cd.extend_from_slice(&crc.to_le_bytes());
    cd.extend_from_slice(&size.to_le_bytes());
    cd.extend_from_slice(&size.to_le_bytes());
    cd.extend_from_slice(&name_len.to_le_bytes());
    cd.extend_from_slice(&[0u8; 12]);
    cd.extend_from_slice(&offset.to_le_bytes());
    cd.extend_from_slice(name);
}

/// Builds a synthetic zip archive whose entry claims an oversized uncompressed payload.
pub(crate) fn build_zip_bomb_header(declared_uncompressed: u32) -> Vec<u8> {
    let mut zip = build_stored_zip(&[("manifest.toml", b"schema_version = 1\n")]);
    if zip.len() > 26 {
        zip[22..26].copy_from_slice(&declared_uncompressed.to_le_bytes());
    }
    if let Some(cd_pos) = zip
        .windows(4)
        .position(|w| w == 0x0201_4b50u32.to_le_bytes())
        && cd_pos + 28 <= zip.len()
    {
        zip[cd_pos + 24..cd_pos + 28].copy_from_slice(&declared_uncompressed.to_le_bytes());
    }
    zip
}

pub(crate) use crate::zip_verify::{has_valid_zip_archive, zip_has_entry};

/// Computes WCAG 2.1 contrast ratio (`1.0..=21.0`) for two `#RRGGBB` hex colors.
pub(crate) fn contrast_ratio_hex(fg: &str, bg: &str) -> Option<f64> {
    let l1 = relative_luminance(parse_hex_rgb(fg)?)?;
    let l2 = relative_luminance(parse_hex_rgb(bg)?)?;
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    Some((hi + 0.05) / (lo + 0.05))
}

fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let raw = hex.strip_prefix('#')?;
    if raw.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&raw[0..2], 16).ok()?;
    let g = u8::from_str_radix(&raw[2..4], 16).ok()?;
    let b = u8::from_str_radix(&raw[4..6], 16).ok()?;
    Some([r, g, b])
}

fn relative_luminance(rgb: [u8; 3]) -> Option<f64> {
    let chan = |v: u8| -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    Some(0.2126 * chan(rgb[0]) + 0.7152 * chan(rgb[1]) + 0.0722 * chan(rgb[2]))
}
