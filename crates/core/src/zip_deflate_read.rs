//! Safe bounded PKZIP reader supporting Stored (`0`) and Deflate (`8`) for verified cursor packs.

use std::collections::BTreeMap;

use crate::config_reload::val_err;
use crate::error::CoreError;
use crate::zip_inflate::inflate_raw_bounded;
use crate::zip_store::{crc32_ieee, validate_archive_entry_path};

const SIG_LOCAL: u32 = 0x0403_4B50;
const SIG_CENTRAL: u32 = 0x0201_4B50;
const SIG_EOCD: u32 = 0x0605_4B50;
const MAX_CURSOR_ZIP_ENTRIES: usize = 512;

/// Extracts regular files matching `prefix` from a verified Stored/Deflate ZIP archive.
///
/// Rejects symlinks, traversal, Windows device names, CRC mismatches, and zip bombs above `max_unpacked`.
pub fn read_zip_entries_under_prefix(
    raw: &[u8],
    prefix: &str,
    max_unpacked: usize,
) -> Result<BTreeMap<String, Vec<u8>>, CoreError> {
    if raw.len() < 22 {
        return Err(val_err("zip.read", "zip archive truncated"));
    }
    let eocd = find_eocd(raw).ok_or_else(|| val_err("zip.read", "missing EOCD"))?;
    let total = u16::from_le_bytes([raw[eocd + 10], raw[eocd + 11]]) as usize;
    let cd_sz = u32::from_le_bytes([
        raw[eocd + 12],
        raw[eocd + 13],
        raw[eocd + 14],
        raw[eocd + 15],
    ]) as usize;
    let cd_off = u32::from_le_bytes([
        raw[eocd + 16],
        raw[eocd + 17],
        raw[eocd + 18],
        raw[eocd + 19],
    ]) as usize;
    if total == 0 || total > MAX_CURSOR_ZIP_ENTRIES {
        return Err(val_err("zip.read", "zip entry count out of bounds"));
    }
    let cd_end = cd_off
        .checked_add(cd_sz)
        .filter(|&end| end <= eocd)
        .ok_or_else(|| val_err("zip.read", "zip central directory out of bounds"))?;
    let mut pos = cd_off;
    let mut out = BTreeMap::new();
    let mut unpacked_sum = 0usize;
    for _ in 0..total {
        pos = step_central_entry(
            raw,
            pos,
            cd_end,
            prefix,
            max_unpacked,
            &mut unpacked_sum,
            &mut out,
        )?;
    }
    Ok(out)
}

fn find_eocd(raw: &[u8]) -> Option<usize> {
    let min_pos = raw.len().saturating_sub(22 + 65535);
    (min_pos..=raw.len() - 22).rev().find(|&pos| {
        u32::from_le_bytes([raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]]) == SIG_EOCD
    })
}

#[allow(clippy::too_many_arguments)]
fn step_central_entry(
    raw: &[u8],
    pos: usize,
    cd_end: usize,
    prefix: &str,
    max_unpacked: usize,
    unpacked_sum: &mut usize,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<usize, CoreError> {
    if pos + 46 > cd_end {
        return Err(val_err("zip.read", "truncated central directory header"));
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
    let ext_attr = u32::from_le_bytes([raw[pos + 38], raw[pos + 39], raw[pos + 40], raw[pos + 41]]);
    let local_off =
        u32::from_le_bytes([raw[pos + 42], raw[pos + 43], raw[pos + 44], raw[pos + 45]]) as usize;
    if sig != SIG_CENTRAL {
        return Err(val_err("zip.read", "invalid central signature"));
    }
    if ((ext_attr >> 16) & 0xF000) == 0xA000 {
        return Err(val_err("zip.symlink", "symlink archive entry rejected"));
    }
    let name_end = pos + 46 + name_len;
    let next_pos = name_end + extra_len + comment_len;
    if next_pos > cd_end {
        return Err(val_err("zip.read", "central header overflow"));
    }
    let name = std::str::from_utf8(&raw[pos + 46..name_end])
        .map_err(|_| val_err("zip.read", "non-UTF8 zip entry name"))?;
    if name.ends_with('/') {
        return Ok(next_pos);
    }
    let Some(rel) = name.strip_prefix(prefix) else {
        return Ok(next_pos);
    };
    if rel.is_empty() || rel.contains('/') {
        return Ok(next_pos);
    }
    validate_archive_entry_path(rel)?;
    *unpacked_sum = unpacked_sum.saturating_add(uncomp_sz);
    if *unpacked_sum > max_unpacked {
        return Err(val_err("zip.read", "unpacked archive exceeds size budget"));
    }
    let payload = decode_local_entry(raw, local_off, method, comp_sz, uncomp_sz, crc)?;
    out.insert(rel.to_owned(), payload);
    Ok(next_pos)
}

fn decode_local_entry(
    raw: &[u8],
    local_off: usize,
    method: u16,
    comp_sz: usize,
    uncomp_sz: usize,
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
    let n_len = u16::from_le_bytes([raw[local_off + 26], raw[local_off + 27]]) as usize;
    let x_len = u16::from_le_bytes([raw[local_off + 28], raw[local_off + 29]]) as usize;
    if sig != SIG_LOCAL {
        return Err(val_err("zip.local", "invalid local signature"));
    }
    let data_start = local_off
        .checked_add(30 + n_len + x_len)
        .ok_or_else(|| val_err("zip.local", "local offset overflow"))?;
    let data_end = data_start
        .checked_add(comp_sz)
        .filter(|&end| end <= raw.len())
        .ok_or_else(|| val_err("zip.local", "local payload out of bounds"))?;
    let comp = &raw[data_start..data_end];
    let payload = match method {
        0 => comp.to_vec(),
        8 => inflate_raw_bounded(comp, uncomp_sz)?,
        _ => return Err(val_err("zip.method", "unsupported zip compression method")),
    };
    if payload.len() != uncomp_sz || crc32_ieee(&payload) != expected_crc {
        return Err(val_err("zip.crc", "zip CRC-32 or length mismatch"));
    }
    Ok(payload)
}
