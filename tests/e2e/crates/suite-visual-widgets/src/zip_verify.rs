//! Pure-Rust PKZIP header and path-traversal validators for `.deskrtheme` bundles.

/// Validates PKZIP signatures, central directory & local headers, and safe paths on all entries.
pub(crate) fn has_valid_zip_archive(bytes: &[u8]) -> bool {
    let Some((cd_entries, cd_size, cd_offset, eocd)) = find_zip_eocd(bytes) else {
        return false;
    };
    if cd_entries == 0 || cd_offset.saturating_add(cd_size) > eocd {
        return false;
    }
    let mut pos = cd_offset;
    for _ in 0..cd_entries {
        if pos + 46 > cd_offset + cd_size || bytes[pos..pos + 4] != 0x0201_4b50u32.to_le_bytes() {
            return false;
        }
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        let local_off = u32::from_le_bytes([
            bytes[pos + 42],
            bytes[pos + 43],
            bytes[pos + 44],
            bytes[pos + 45],
        ]) as usize;
        if pos + 46 + name_len + extra_len + comment_len > cd_offset + cd_size {
            return false;
        }
        let Ok(cd_name) = std::str::from_utf8(&bytes[pos + 46..pos + 46 + name_len]) else {
            return false;
        };
        if !is_safe_zip_entry_name(cd_name)
            || !local_header_matches(bytes, local_off, cd_offset, cd_name)
        {
            return false;
        }
        pos += 46 + name_len + extra_len + comment_len;
    }
    pos == cd_offset + cd_size
}

/// Returns `true` when `bytes` is a valid safe PKZIP archive containing `target_name`.
pub(crate) fn zip_has_entry(bytes: &[u8], target_name: &str) -> bool {
    let Some((cd_entries, cd_size, cd_offset, _)) = find_zip_eocd(bytes) else {
        return false;
    };
    let mut pos = cd_offset;
    for _ in 0..cd_entries {
        if pos + 46 > cd_offset + cd_size {
            return false;
        }
        let name_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
        let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
        if pos + 46 + name_len + extra_len + comment_len > cd_offset + cd_size {
            return false;
        }
        if let Ok(name) = std::str::from_utf8(&bytes[pos + 46..pos + 46 + name_len])
            && name == target_name
        {
            return true;
        }
        pos += 46 + name_len + extra_len + comment_len;
    }
    false
}

fn find_zip_eocd(bytes: &[u8]) -> Option<(usize, usize, usize, usize)> {
    if bytes.len() < 22 || !bytes.starts_with(&0x0403_4b50u32.to_le_bytes()) {
        return None;
    }
    let eocd = bytes
        .windows(4)
        .rposition(|w| w == 0x0605_4b50u32.to_le_bytes())?;
    if eocd + 22 > bytes.len() {
        return None;
    }
    let comment_len = u16::from_le_bytes([bytes[eocd + 20], bytes[eocd + 21]]) as usize;
    if eocd + 22 + comment_len != bytes.len() {
        return None;
    }
    let entries = u16::from_le_bytes([bytes[eocd + 10], bytes[eocd + 11]]) as usize;
    let cd_size = u32::from_le_bytes([
        bytes[eocd + 12],
        bytes[eocd + 13],
        bytes[eocd + 14],
        bytes[eocd + 15],
    ]) as usize;
    let cd_offset = u32::from_le_bytes([
        bytes[eocd + 16],
        bytes[eocd + 17],
        bytes[eocd + 18],
        bytes[eocd + 19],
    ]) as usize;
    Some((entries, cd_size, cd_offset, eocd))
}

fn local_header_matches(bytes: &[u8], local_off: usize, cd_offset: usize, cd_name: &str) -> bool {
    if local_off + 30 > cd_offset || bytes[local_off..local_off + 4] != 0x0403_4b50u32.to_le_bytes()
    {
        return false;
    }
    let name_len = u16::from_le_bytes([bytes[local_off + 26], bytes[local_off + 27]]) as usize;
    if local_off + 30 + name_len > cd_offset {
        return false;
    }
    let Ok(local_name) = std::str::from_utf8(&bytes[local_off + 30..local_off + 30 + name_len])
    else {
        return false;
    };
    local_name == cd_name && is_safe_zip_entry_name(local_name)
}

fn is_safe_zip_entry_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.starts_with('/')
        && !name.starts_with('\\')
        && !name.contains(':')
}
