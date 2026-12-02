//! Memory-safe pure-Rust PKZIP (`method = 0` Stored) archive reader and writer for `.deskrtheme` (`M2.4`).

use std::collections::BTreeMap;

use crate::config_reload::val_err;
use crate::error::CoreError;

/// Maximum `.deskrtheme` archive size (`16 MiB`).
pub const MAX_THEME_ARCHIVE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum file entries allowed in a `.deskrtheme` archive.
pub const MAX_THEME_ARCHIVE_ENTRIES: usize = 64;

const SIG_LOCAL: u32 = 0x0403_4B50;
const SIG_CENTRAL: u32 = 0x0201_4B50;
const SIG_EOCD: u32 = 0x0605_4B50;

/// Computes standard IEEE 802.3 CRC-32 used by PKZIP headers.
#[must_use]
pub fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Validates that a relative archive entry path is safe against traversal and device injection.
pub fn validate_archive_entry_path(name: &str) -> Result<(), CoreError> {
    crate::asset_security::validate_safe_relative_path(name)
        .map_err(|_| val_err("zip.path", "unsafe or invalid archive entry path"))
}

/// Encodes `(relative_path, payload)` entries into a standard PKZIP Stored (`method = 0`) byte buffer.
pub fn write_stored_zip(entries: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, CoreError> {
    if entries.is_empty() || entries.len() > MAX_THEME_ARCHIVE_ENTRIES {
        return Err(val_err("zip.write", "invalid entry count"));
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut total_payload = 0usize;

    for (name, data) in entries {
        validate_archive_entry_path(name)?;
        total_payload = total_payload.saturating_add(data.len());
        if total_payload > MAX_THEME_ARCHIVE_BYTES {
            return Err(val_err("zip.write", "archive exceeds 16 MiB limit"));
        }
        let local_offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let len_u32 = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        append_local_header(&mut out, name_bytes, crc, len_u32);
        out.extend_from_slice(data);
        append_central_header(
            &mut central,
            name_bytes,
            name_len,
            crc,
            len_u32,
            local_offset,
        );
    }

    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);
    out.extend_from_slice(&SIG_EOCD.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

fn append_local_header(out: &mut Vec<u8>, name: &[u8], crc: u32, len: u32) {
    out.extend_from_slice(&SIG_LOCAL.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // version needed 2.0
    out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 bit
    out.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Stored
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(name);
}

fn append_central_header(
    central: &mut Vec<u8>,
    name: &[u8],
    name_len: u16,
    crc: u32,
    len: u32,
    local_offset: u32,
) {
    central.extend_from_slice(&SIG_CENTRAL.to_le_bytes());
    central.extend_from_slice(&20u16.to_le_bytes());
    central.extend_from_slice(&20u16.to_le_bytes());
    central.extend_from_slice(&0x0800u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&crc.to_le_bytes());
    central.extend_from_slice(&len.to_le_bytes());
    central.extend_from_slice(&len.to_le_bytes());
    central.extend_from_slice(&name_len.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u16.to_le_bytes());
    central.extend_from_slice(&0u32.to_le_bytes());
    central.extend_from_slice(&local_offset.to_le_bytes());
    central.extend_from_slice(name);
}

/// Parses and CRC-verifies a bounded PKZIP Stored archive, rejecting traversal and zip bombs.
pub fn read_stored_zip(raw: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, CoreError> {
    if raw.len() < 22 || raw.len() > MAX_THEME_ARCHIVE_BYTES {
        return Err(val_err("zip.read", "archive size out of bounds"));
    }
    let eocd_pos = find_eocd(raw).ok_or_else(|| val_err("zip.read", "missing EOCD signature"))?;
    let total_entries = u16::from_le_bytes([raw[eocd_pos + 10], raw[eocd_pos + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        raw[eocd_pos + 12],
        raw[eocd_pos + 13],
        raw[eocd_pos + 14],
        raw[eocd_pos + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        raw[eocd_pos + 16],
        raw[eocd_pos + 17],
        raw[eocd_pos + 18],
        raw[eocd_pos + 19],
    ]) as usize;
    if total_entries == 0 || total_entries > MAX_THEME_ARCHIVE_ENTRIES {
        return Err(val_err("zip.read", "entry count out of bounds"));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| val_err("zip.read", "central directory overflow"))?;
    if cd_end > eocd_pos {
        return Err(val_err("zip.read", "central directory out of bounds"));
    }
    read_central_entries(raw, cd_offset, cd_end, total_entries)
}

fn find_eocd(raw: &[u8]) -> Option<usize> {
    let min_pos = raw.len().saturating_sub(22 + 65535);
    (min_pos..=raw.len() - 22).rev().find(|&pos| {
        u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) == SIG_EOCD
    })
}

fn read_central_entries(
    raw: &[u8],
    mut pos: usize,
    cd_end: usize,
    expected_entries: usize,
) -> Result<BTreeMap<String, Vec<u8>>, CoreError> {
    let mut files = BTreeMap::new();
    let mut unpacked_sum = 0usize;
    for _ in 0..expected_entries {
        let (name, payload, next_pos) = parse_central_entry(raw, pos, cd_end, &mut unpacked_sum)?;
        if files.contains_key(&name) {
            return Err(val_err("zip.dup", "duplicate archive entry rejected"));
        }
        files.insert(name, payload);
        pos = next_pos;
    }
    Ok(files)
}

fn parse_central_entry(
    raw: &[u8],
    pos: usize,
    cd_end: usize,
    unpacked_sum: &mut usize,
) -> Result<(String, Vec<u8>, usize), CoreError> {
    if pos + 46 > cd_end {
        return Err(val_err("zip.read", "truncated central header"));
    }
    let sig = u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]);
    let method = u16::from_le_bytes([raw[pos + 10], raw[pos + 11]]);
    let crc = u32::from_le_bytes([raw[pos + 16], raw[pos + 17], raw[pos + 18], raw[pos + 19]]);
    let comp_sz =
        u32::from_le_bytes([raw[pos + 20], raw[pos + 21], raw[pos + 22], raw[pos + 23]]) as usize;
    let uncomp_sz =
        u32::from_le_bytes([raw[pos + 24], raw[pos + 25], raw[pos + 26], raw[pos + 27]]) as usize;
    let name_len = u16::from_le_bytes([raw[pos + 28], raw[pos + 29]]) as usize;
    let extra_len = u16::from_le_bytes([raw[pos + 30], raw[pos + 31]]) as usize;
    let comment_len = u16::from_le_bytes([raw[pos + 32], raw[pos + 33]]) as usize;
    let ext_attr =
        u32::from_le_bytes([raw[pos + 38], raw[pos + 39], raw[pos + 40], raw[pos + 41]]);
    let local_off =
        u32::from_le_bytes([raw[pos + 42], raw[pos + 43], raw[pos + 44], raw[pos + 45]]) as usize;
    if ((ext_attr >> 16) & 0xF000) == 0xA000 {
        return Err(val_err("zip.symlink", "symlink archive entry rejected"));
    }
    if sig != SIG_CENTRAL || method != 0 || comp_sz != uncomp_sz {
        return Err(val_err("zip.read", "unsupported zip compression or header"));
    }
    let name_end = pos + 46 + name_len;
    let next_pos = name_end + extra_len + comment_len;
    if next_pos > cd_end {
        return Err(val_err("zip.read", "central header name/extra overflow"));
    }
    let name = std::str::from_utf8(&raw[pos + 46..name_end])
        .map_err(|_| val_err("zip.read", "non-UTF8 entry name"))?;
    validate_archive_entry_path(name)?;
    *unpacked_sum = unpacked_sum.saturating_add(uncomp_sz);
    if *unpacked_sum > MAX_THEME_ARCHIVE_BYTES {
        return Err(val_err("zip.read", "unpacked size exceeds 16 MiB"));
    }
    let payload = extract_local_payload(raw, local_off, name, uncomp_sz, crc)?;
    Ok((name.to_owned(), payload, next_pos))
}

fn extract_local_payload(
    raw: &[u8],
    local_off: usize,
    expected_name: &str,
    size: usize,
    expected_crc: u32,
) -> Result<Vec<u8>, CoreError> {
    if local_off + 30 > raw.len() {
        return Err(val_err("zip.local", "truncated local header"));
    }
    let sig = u32::from_le_bytes([
        raw[local_off],
        raw[local_off + 1],
        raw[local_off + 2],
        raw[local_off + 3],
    ]);
    let method = u16::from_le_bytes([raw[local_off + 8], raw[local_off + 9]]);
    let local_sz = u32::from_le_bytes([
        raw[local_off + 22],
        raw[local_off + 23],
        raw[local_off + 24],
        raw[local_off + 25],
    ]) as usize;
    let n_len = u16::from_le_bytes([raw[local_off + 26], raw[local_off + 27]]) as usize;
    let x_len = u16::from_le_bytes([raw[local_off + 28], raw[local_off + 29]]) as usize;
    if sig != SIG_LOCAL || method != 0 || local_sz != size {
        return Err(val_err("zip.local", "invalid local header"));
    }
    let name_end = local_off
        .checked_add(30 + n_len)
        .ok_or_else(|| val_err("zip.local", "local header name overflow"))?;
    let data_start = name_end
        .checked_add(x_len)
        .ok_or_else(|| val_err("zip.local", "local header overflow"))?;
    let data_end = data_start
        .checked_add(size)
        .ok_or_else(|| val_err("zip.local", "local payload overflow"))?;
    if data_end > raw.len() {
        return Err(val_err("zip.local", "truncated local payload"));
    }
    if &raw[local_off + 30..name_end] != expected_name.as_bytes() {
        return Err(val_err("zip.local", "local/central header name mismatch"));
    }
    let slice = &raw[data_start..data_end];
    if crc32_ieee(slice) != expected_crc {
        return Err(val_err("zip.crc", "CRC-32 mismatch"));
    }
    Ok(slice.to_vec())
}
