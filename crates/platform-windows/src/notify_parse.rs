//! Bounds-checked parser for Win32 `FILE_NOTIFY_INFORMATION` record chains.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use deskr_platform::WatchEvent;
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED,
    FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_NOTIFY_INFORMATION,
};

pub(crate) fn parse_notify_records(
    root: &Path,
    buffer: &[u32],
    bytes: u32,
    pending_rename_old: &mut Option<PathBuf>,
) -> Vec<WatchEvent> {
    let byte_len = (bytes as usize).min(std::mem::size_of_val(buffer));
    // SAFETY: `buffer` is valid for `byte_len` bytes written by `ReadDirectoryChangesW`.
    let raw = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), byte_len) };
    let header_size = std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
    let mut events = Vec::new();
    let mut offset = 0usize;

    while offset.is_multiple_of(4) && offset.saturating_add(header_size) <= raw.len() {
        // SAFETY: `offset` is 4-byte aligned and within `raw` bounds for `FILE_NOTIFY_INFORMATION`.
        let info = unsafe { &*(raw.as_ptr().add(offset).cast::<FILE_NOTIFY_INFORMATION>()) };
        let name_bytes = info.FileNameLength as usize;
        let name_end = offset
            .saturating_add(header_size)
            .saturating_add(name_bytes);
        if name_end > raw.len() || !name_bytes.is_multiple_of(2) {
            break;
        }
        let u16_len = name_bytes / 2;
        let wide_ptr = {
            // SAFETY: `offset + header_size` is 2-byte aligned and `[..u16_len]` lies within `raw`.
            unsafe { raw.as_ptr().add(offset + header_size).cast::<u16>() }
        };
        // SAFETY: `wide_ptr` is aligned for `u16` and valid for `u16_len` elements inside `raw`.
        let wide = unsafe { std::slice::from_raw_parts(wide_ptr, u16_len) };
        let full_path = root.join(OsString::from_wide(wide));
        push_action_event(info.Action, full_path, pending_rename_old, &mut events);

        if info.NextEntryOffset == 0 {
            break;
        }
        let next = offset.saturating_add(info.NextEntryOffset as usize);
        if next <= offset {
            break;
        }
        offset = next;
    }
    events
}

fn push_action_event(
    action: FILE_ACTION,
    path: PathBuf,
    pending_rename_old: &mut Option<PathBuf>,
    events: &mut Vec<WatchEvent>,
) {
    if action != FILE_ACTION_RENAMED_NEW_NAME
        && let Some(old_path) = pending_rename_old.take()
    {
        events.push(WatchEvent::Removed(old_path));
    }

    match action {
        FILE_ACTION_ADDED => events.push(WatchEvent::Created(path)),
        FILE_ACTION_REMOVED => events.push(WatchEvent::Removed(path)),
        FILE_ACTION_MODIFIED => events.push(WatchEvent::Modified(path)),
        FILE_ACTION_RENAMED_OLD_NAME => {
            *pending_rename_old = Some(path);
        }
        FILE_ACTION_RENAMED_NEW_NAME => match pending_rename_old.take() {
            Some(old_path) => events.push(WatchEvent::Renamed {
                old_path,
                new_path: path,
            }),
            None => events.push(WatchEvent::Created(path)),
        },
        _ => {}
    }
}
