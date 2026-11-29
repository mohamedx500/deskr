//! Memory-safe `.cur` and `.ani` binary validation, fuzzing, and multi-DPI `.cur` encoding (`M2.3`).

use crate::config_reload::val_err;
use crate::error::CoreError;

/// Hard size ceiling (`4 MiB`) on untrusted `.cur` / `.ani` files.
pub const MAX_CURSOR_FILE_BYTES: usize = 4 * 1024 * 1024;
const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Detected binary cursor container format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorFormatKind {
    /// Static Windows cursor (`.cur`, `ICONDIR.idType == 2`).
    Cur,
    /// Animated RIFF `ACON` Windows cursor (`.ani`).
    Ani,
}

/// Validated metadata extracted from a `.cur` or `.ani` binary header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorBinaryMeta {
    /// Container kind (`.cur` or `.ani`).
    pub kind: CursorFormatKind,
    /// Number of resolution entries (`.cur`) or animation frames (`.ani`).
    pub frame_count: u16,
    /// Primary frame width in pixels (`1..=256`).
    pub primary_width: u16,
    /// Primary frame height in pixels (`1..=256`).
    pub primary_height: u16,
    /// Primary frame X hotspot in pixels.
    pub hotspot_x: u16,
    /// Primary frame Y hotspot in pixels.
    pub hotspot_y: u16,
}

/// Single BGRA8 cursor bitmap frame to pack into a `.cur` container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorBitmapFrame {
    /// Width in pixels (`16..=256`).
    pub width: u16,
    /// Height in pixels (`16..=256`).
    pub height: u16,
    /// Hotspot X coordinate (`0..width`).
    pub hotspot_x: u16,
    /// Hotspot Y coordinate (`0..height`).
    pub hotspot_y: u16,
    /// Straight BGRA8 pixels (`width * height * 4` bytes, top-down).
    pub bgra: Vec<u8>,
}

/// Validates untrusted `.cur` or `.ani` bytes before allowing any OS cursor mutation.
pub fn validate_cursor_bytes(raw: &[u8]) -> Result<CursorBinaryMeta, CoreError> {
    if raw.len() < 12 || raw.len() > MAX_CURSOR_FILE_BYTES {
        return Err(val_err("cursor_bytes", "cursor file size out of bounds"));
    }
    if raw.starts_with(b"RIFF") {
        validate_ani_bytes(raw)
    } else {
        validate_cur_or_ico_bytes(raw, false)
    }
}

/// Panic-free fuzz entrypoint exercising `.cur` and `.ani` binary validation.
pub fn fuzz_parse_cursor(raw: &[u8]) {
    if raw.len() <= MAX_CURSOR_FILE_BYTES {
        let _ = validate_cursor_bytes(raw);
    }
}

fn validate_cur_or_ico_bytes(raw: &[u8], allow_ico: bool) -> Result<CursorBinaryMeta, CoreError> {
    if raw.len() < 22 {
        return Err(val_err("cur", "truncated ICONDIR header"));
    }
    let reserved = u16::from_le_bytes([raw[0], raw[1]]);
    let id_type = u16::from_le_bytes([raw[2], raw[3]]);
    let count = u16::from_le_bytes([raw[4], raw[5]]);
    let valid_type = id_type == 2 || (allow_ico && id_type == 1);
    if reserved != 0 || !valid_type || !(1..=64).contains(&count) {
        return Err(val_err("cur", "invalid ICONDIR header fields"));
    }
    let dir_end = 6usize + usize::from(count) * 16;
    if raw.len() < dir_end {
        return Err(val_err("cur", "truncated ICONDIRENTRY table"));
    }
    let mut primary = None;
    for i in 0..usize::from(count) {
        let base = 6 + i * 16;
        let entry = &raw[base..base + 16];
        let meta = validate_single_dir_entry(raw, entry, id_type == 2)?;
        if primary.is_none() {
            primary = Some(meta);
        }
    }
    let (w, h, hx, hy) = primary.ok_or_else(|| val_err("cur", "no valid cursor frame"))?;
    Ok(CursorBinaryMeta {
        kind: CursorFormatKind::Cur,
        frame_count: count,
        primary_width: w,
        primary_height: h,
        hotspot_x: hx,
        hotspot_y: hy,
    })
}

fn validate_single_dir_entry(
    raw: &[u8],
    entry: &[u8],
    is_cur: bool,
) -> Result<(u16, u16, u16, u16), CoreError> {
    let w = if entry[0] == 0 {
        256
    } else {
        u16::from(entry[0])
    };
    let h = if entry[1] == 0 {
        256
    } else {
        u16::from(entry[1])
    };
    let hx = if is_cur {
        u16::from_le_bytes([entry[4], entry[5]])
    } else {
        0
    };
    let hy = if is_cur {
        u16::from_le_bytes([entry[6], entry[7]])
    } else {
        0
    };
    let bytes_in_res = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
    let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
    let end = offset
        .checked_add(bytes_in_res)
        .ok_or_else(|| val_err("cur", "entry offset overflow"))?;
    if bytes_in_res < 40 || end > raw.len() {
        return Err(val_err("cur", "entry image slice out of bounds"));
    }
    let img = &raw[offset..end];
    validate_embedded_image(img, w, h)?;
    if hx > w || hy > h {
        return Err(val_err("cur", "hotspot exceeds cursor frame bounds"));
    }
    Ok((w, h, hx, hy))
}

fn validate_embedded_image(img: &[u8], dir_w: u16, dir_h: u16) -> Result<(), CoreError> {
    if img.starts_with(&PNG_SIG) {
        if img.len() < 24 || &img[12..16] != b"IHDR" {
            return Err(val_err("cur.png", "invalid embedded PNG IHDR"));
        }
        let pw = u32::from_be_bytes([img[16], img[17], img[18], img[19]]);
        let ph = u32::from_be_bytes([img[20], img[21], img[22], img[23]]);
        if pw == 0 || ph == 0 || pw > 256 || ph > 256 {
            return Err(val_err("cur.png", "embedded PNG dimensions out of range"));
        }
        return Ok(());
    }
    let bi_size = u32::from_le_bytes([img[0], img[1], img[2], img[3]]);
    let bi_w = i32::from_le_bytes([img[4], img[5], img[6], img[7]]);
    let bi_h = i32::from_le_bytes([img[8], img[9], img[10], img[11]]);
    let bpp = u16::from_le_bytes([img[14], img[15]]);
    if bi_size != 40
        || bi_w != i32::from(dir_w)
        || bi_h != i32::from(dir_h) * 2
        || !matches!(bpp, 1 | 4 | 8 | 24 | 32)
    {
        return Err(val_err("cur.dib", "invalid BITMAPINFOHEADER"));
    }
    Ok(())
}

fn validate_ani_bytes(raw: &[u8]) -> Result<CursorBinaryMeta, CoreError> {
    if &raw[8..12] != b"ACON" {
        return Err(val_err("ani", "RIFF form is not ACON"));
    }
    let riff_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let limit = riff_len.saturating_add(8).min(raw.len());
    let mut anih_frames: Option<u16> = None;
    let mut first_icon: Option<CursorBinaryMeta> = None;
    walk_riff_chunks(&raw[12..limit], &mut anih_frames, &mut first_icon)?;
    let frames = anih_frames.ok_or_else(|| val_err("ani", "missing anih header"))?;
    let icon = first_icon.ok_or_else(|| val_err("ani", "missing icon frame"))?;
    Ok(CursorBinaryMeta {
        kind: CursorFormatKind::Ani,
        frame_count: frames,
        ..icon
    })
}

fn walk_riff_chunks(
    buf: &[u8],
    anih_frames: &mut Option<u16>,
    first_icon: &mut Option<CursorBinaryMeta>,
) -> Result<(), CoreError> {
    let mut pos = 0usize;
    while pos + 8 <= buf.len() {
        let tag = &buf[pos..pos + 4];
        let len =
            u32::from_le_bytes([buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]]) as usize;
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .ok_or_else(|| val_err("ani", "RIFF chunk overflow"))?;
        if data_end > buf.len() {
            return Err(val_err("ani", "truncated RIFF chunk"));
        }
        let payload = &buf[data_start..data_end];
        if tag == b"anih" {
            if payload.len() < 36 {
                return Err(val_err("ani", "anih chunk < 36 bytes"));
            }
            let cb = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
            let n_frames = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
            if cb < 36 || !(1..=512).contains(&n_frames) {
                return Err(val_err("ani", "invalid anih frame count"));
            }
            *anih_frames = Some(n_frames as u16);
        } else if tag == b"icon" && first_icon.is_none() {
            *first_icon = Some(validate_cur_or_ico_bytes(payload, true)?);
        } else if tag == b"LIST" && payload.len() >= 4 {
            walk_riff_chunks(&payload[4..], anih_frames, first_icon)?;
        }
        pos = data_end + (len & 1);
    }
    Ok(())
}

/// Encodes one or more BGRA8 [`CursorBitmapFrame`]s into a standard Windows `.cur` binary.
pub fn encode_cur_frames(frames: &[CursorBitmapFrame]) -> Result<Vec<u8>, CoreError> {
    if frames.is_empty() || frames.len() > 16 {
        return Err(val_err("cur_encode", "expected 1..=16 cursor frames"));
    }
    let mut payloads = Vec::with_capacity(frames.len());
    for f in frames {
        payloads.push(encode_dib_cursor_payload(f)?);
    }
    let header_bytes = 6 + frames.len() * 16;
    let total_bytes: usize = header_bytes + payloads.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(total_bytes);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());

    let mut offset = header_bytes as u32;
    for (f, payload) in frames.iter().zip(&payloads) {
        out.push(if f.width == 256 { 0 } else { f.width as u8 });
        out.push(if f.height == 256 { 0 } else { f.height as u8 });
        out.push(0);
        out.push(0);
        out.extend_from_slice(&f.hotspot_x.min(f.width.saturating_sub(1)).to_le_bytes());
        out.extend_from_slice(&f.hotspot_y.min(f.height.saturating_sub(1)).to_le_bytes());
        let len_u32 = payload.len() as u32;
        out.extend_from_slice(&len_u32.to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset = offset.saturating_add(len_u32);
    }
    for payload in payloads {
        out.extend_from_slice(&payload);
    }
    Ok(out)
}

fn encode_dib_cursor_payload(f: &CursorBitmapFrame) -> Result<Vec<u8>, CoreError> {
    if !(16..=256).contains(&f.width) || !(16..=256).contains(&f.height) {
        return Err(val_err("cur_encode", "frame dimensions must be 16..=256"));
    }
    let w = usize::from(f.width);
    let h = usize::from(f.height);
    if f.bgra.len() != w * h * 4 {
        return Err(val_err("cur_encode", "bgra buffer size mismatch"));
    }
    let and_row_bytes = w.div_ceil(32) * 4;
    let xor_bytes = w * h * 4;
    let and_bytes = and_row_bytes * h;
    let mut buf = Vec::with_capacity(40 + xor_bytes + and_bytes);
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&((h as i32) * 2).to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&32u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&((xor_bytes + and_bytes) as u32).to_le_bytes());
    buf.extend_from_slice(&[0u8; 16]);

    // Bottom-up 32-bpp BGRA XOR plane
    for row in (0..h).rev() {
        let start = row * w * 4;
        buf.extend_from_slice(&f.bgra[start..start + w * 4]);
    }
    // Bottom-up 1-bpp AND mask (`1` where alpha == 0, `0` otherwise)
    for row in (0..h).rev() {
        let mut mask_row = vec![0u8; and_row_bytes];
        for x in 0..w {
            let alpha = f.bgra[(row * w + x) * 4 + 3];
            if alpha == 0 {
                mask_row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        buf.extend_from_slice(&mask_row);
    }
    Ok(buf)
}
