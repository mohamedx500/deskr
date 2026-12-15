//! Read-only COM `IFolderView` desktop item reader, persistent `ShellItemIdentity` builder,
//! and ephemeral-PIDL Shell launcher (zero process injection, zero persistent PIDLs).

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use deskr_core::sha256::sha256_hex;
use deskr_core::{FileObjectId, JournaledDesktopItem, MonitorDescriptor, ShellItemIdentity};
use deskr_platform::{PlatformError, ShellExecutor};
use windows::Win32::Foundation::{CloseHandle, HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileIdInfo, GetFileInformationByHandleEx,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile,
    IServiceProvider, STGM_READ,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::{
    ITEMIDLIST, STRRET, STRRET_CSTR, STRRET_OFFSET, STRRET_WSTR,
};
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, IFolderView, IShellBrowser, IShellFolder, IShellLinkW, IShellWindows,
    SEE_MASK_IDLIST, SHELLEXECUTEINFOW, SHGDN_FORPARSING, SHGDN_INFOLDER, SHGDN_NORMAL, SHGDNF,
    SHParseDisplayName, SID_STopLevelBrowser, SLGP_RAWPATH, SVGIO_ALLVIEW, SWC_DESKTOP,
    SWFO_NEEDDISPATCH, ShellExecuteExW, ShellLink, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, w};

use crate::icon_extract::ComApartmentGuard;
use crate::shell_ops::WindowsShellOps;

#[path = "shell_desktop_view_metrics.rs"]
mod metrics;
#[path = "shell_desktop_view_pos.rs"]
mod pos;
pub use metrics::{NativeDesktopMetrics, read_native_desktop_metrics};
pub use pos::{
    cursor_screen_pos_px, is_point_over_native_desktop, position_native_desktop_items,
    release_active_mouse_capture,
};

pub(super) struct OwnedPidl(pub(super) *mut ITEMIDLIST);

impl Drop for OwnedPidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: PIDL was allocated by COM (`IFolderView::Item` or `SHParseDisplayName`).
            unsafe { CoTaskMemFree(Some(self.0.cast::<c_void>())) };
        }
    }
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is an owned Win32 handle opened by `CreateFileW`.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// Reads all visible items from the native Windows desktop shell (`IFolderView`) read-only.
///
/// Captures persistent type-specific [`ShellItemIdentity`] plus original pixel position,
/// monitor ID, and DPI context. Child PIDLs are ephemeral and freed before returning.
pub fn read_native_desktop_items(
    monitors: &[MonitorDescriptor],
) -> Result<Vec<JournaledDesktopItem>, PlatformError> {
    let _com = ComApartmentGuard::init_sta()?;
    let (folder_view, shell_folder) = open_desktop_folder_view()?;
    // SAFETY: `folder_view` is a live COM `IFolderView` on this STA thread.
    let count = unsafe { folder_view.ItemCount(SVGIO_ALLVIEW) }
        .map_err(|e| PlatformError::OperationFailed(format!("IFolderView::ItemCount: {e}")))?;
    let lv_origin = metrics::query_listview_client_origin_px();
    let mut items = Vec::with_capacity(usize::try_from(count.max(0)).unwrap_or(0));
    for idx in 0..count {
        if let Some(entry) =
            read_single_desktop_item(&folder_view, &shell_folder, idx, lv_origin, monitors)
        {
            items.push(entry);
        }
    }
    Ok(items)
}

pub(super) fn open_desktop_folder_view() -> Result<(IFolderView, IShellFolder), PlatformError> {
    // SAFETY: `ShellWindows` is the standard documented Shell COM automation class.
    let windows_com: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL) }
        .map_err(|e| {
        PlatformError::OperationFailed(format!("CoCreateInstance(ShellWindows): {e}"))
    })?;
    let mut hwnd_out = 0i32;
    let loc = VARIANT::from(i32::try_from(CSIDL_DESKTOP).unwrap_or(0));
    let empty = VARIANT::default();
    // SAFETY: Documented read-only `FindWindowSW(CSIDL_DESKTOP, SWC_DESKTOP)` lookup.
    let dispatch = unsafe {
        windows_com.FindWindowSW(
            &loc,
            &empty,
            SWC_DESKTOP,
            &raw mut hwnd_out,
            SWFO_NEEDDISPATCH,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("IShellWindows::FindWindowSW: {e}")))?;

    let sp: IServiceProvider = dispatch
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast IServiceProvider: {e}")))?;
    // SAFETY: Queries standard `SID_STopLevelBrowser` for `IShellBrowser`.
    let browser: IShellBrowser = unsafe { sp.QueryService(&SID_STopLevelBrowser) }
        .map_err(|e| PlatformError::OperationFailed(format!("QueryService(IShellBrowser): {e}")))?;
    // SAFETY: Retrieves active desktop `IShellView`.
    let shell_view = unsafe { browser.QueryActiveShellView() }
        .map_err(|e| PlatformError::OperationFailed(format!("QueryActiveShellView: {e}")))?;
    let folder_view: IFolderView = shell_view
        .cast()
        .map_err(|e| PlatformError::OperationFailed(format!("cast IFolderView: {e}")))?;
    // SAFETY: Retrieves parent desktop `IShellFolder` via `IFolderView::GetFolder`.
    let shell_folder: IShellFolder = unsafe { folder_view.GetFolder() }
        .map_err(|e| PlatformError::OperationFailed(format!("IFolderView::GetFolder: {e}")))?;
    Ok((folder_view, shell_folder))
}

fn read_single_desktop_item(
    folder_view: &IFolderView,
    shell_folder: &IShellFolder,
    idx: i32,
    lv_origin: (i32, i32),
    monitors: &[MonitorDescriptor],
) -> Option<JournaledDesktopItem> {
    // SAFETY: `idx` is within `0..ItemCount`; returned PIDL is freed by `OwnedPidl`.
    let raw_pidl = unsafe { folder_view.Item(idx) }.ok()?;
    let pidl = OwnedPidl(raw_pidl);
    if pidl.0.is_null() {
        return None;
    }

    let parsing_name = get_display_name(shell_folder, pidl.0, SHGDN_FORPARSING)?;
    let infolder_parsing = get_display_name(
        shell_folder,
        pidl.0,
        SHGDNF(SHGDN_FORPARSING.0 | SHGDN_INFOLDER.0),
    );
    let display_name = get_display_name(shell_folder, pidl.0, SHGDN_NORMAL)
        .unwrap_or_else(|| parsing_name.clone());

    // SAFETY: `pidl.0` is a valid child PIDL from `folder_view.Item`.
    let original_pos_px = unsafe { folder_view.GetItemPosition(pidl.0) }
        .ok()
        .map(|pt| (pt.x + lv_origin.0, pt.y + lv_origin.1));

    let (monitor_id, dpi) = resolve_monitor_context(original_pos_px, monitors);
    let identity =
        metrics::classify_desktop_shell_identity(&parsing_name, infolder_parsing.as_deref());

    Some(JournaledDesktopItem {
        identity,
        display_name,
        original_pos_px,
        monitor_id,
        dpi,
        hidden_in_box: None,
    })
}

fn resolve_monitor_context(
    pos_px: Option<(i32, i32)>,
    monitors: &[MonitorDescriptor],
) -> (Option<String>, u32) {
    if let Some((x, y)) = pos_px
        && let Some(mon) = monitors.iter().find(|m| {
            x >= m.bounds_px.x
                && x < m.bounds_px.x.saturating_add(m.bounds_px.width)
                && y >= m.bounds_px.y
                && y < m.bounds_px.y.saturating_add(m.bounds_px.height)
        })
    {
        return (Some(mon.stable_id.clone()), mon.dpi.max(96));
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map_or((None, 96), |m| (Some(m.stable_id.clone()), m.dpi.max(96)))
}

pub(super) fn get_display_name(
    folder: &IShellFolder,
    pidl: *const ITEMIDLIST,
    flags: windows::Win32::UI::Shell::SHGDNF,
) -> Option<String> {
    let mut strret = STRRET::default();
    // SAFETY: `folder` and `pidl` are valid COM/Shell pointers on this STA thread.
    unsafe { folder.GetDisplayNameOf(pidl, flags, &raw mut strret) }.ok()?;
    strret_to_string(&strret, pidl)
}

fn strret_to_string(strret: &STRRET, pidl: *const ITEMIDLIST) -> Option<String> {
    match strret.uType {
        t if t == u32::try_from(STRRET_WSTR.0).unwrap_or(0) => {
            // SAFETY: Union variant `pOleStr` is active when `uType == STRRET_WSTR`.
            let ptr = unsafe { strret.Anonymous.pOleStr };
            if ptr.is_null() {
                return None;
            }
            // SAFETY: `ptr` is a NUL-terminated UTF-16 string allocated by COM task allocator.
            let out = unsafe { ptr.to_string() }.ok();
            // SAFETY: Matches COM ownership rules for `STRRET_WSTR`.
            unsafe { CoTaskMemFree(Some(ptr.0.cast::<c_void>())) };
            out
        }
        t if t == u32::try_from(STRRET_CSTR.0).unwrap_or(2) => {
            // SAFETY: Union variant `cStr` is active when `uType == STRRET_CSTR`.
            let bytes = unsafe { &strret.Anonymous.cStr };
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            Some(String::from_utf8_lossy(&bytes[..end]).into_owned())
        }
        t if t == u32::try_from(STRRET_OFFSET.0).unwrap_or(1) => {
            // SAFETY: Union variant `uOffset` points to a NUL-terminated byte string inside `pidl`.
            let off = unsafe { strret.Anonymous.uOffset } as usize;
            if pidl.is_null() {
                return None;
            }
            // SAFETY: `pidl` buffer contains the ANSI display name at `off`.
            let start = unsafe { pidl.cast::<u8>().add(off) };
            let mut len = 0usize;
            while len < 1024 {
                // SAFETY: Scans until terminating NUL byte within bounded 1024-byte ceiling.
                if unsafe { *start.add(len) } == 0 {
                    break;
                }
                len += 1;
            }
            // SAFETY: `start..start+len` is valid within `pidl`.
            let slice = unsafe { std::slice::from_raw_parts(start, len) };
            Some(String::from_utf8_lossy(slice).into_owned())
        }
        _ => None,
    }
}

/// Builds a persistent type-specific [`ShellItemIdentity`] for a filesystem file, folder, or `.lnk`.
#[must_use]
pub fn build_filesystem_or_shortcut_identity(path: &Path, is_dir: bool) -> ShellItemIdentity {
    let raw_path = path.to_string_lossy().into_owned();
    let file_id = read_file_object_id(path);
    let is_lnk = !is_dir
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"));
    if is_lnk {
        let (target_path, args_hash_hex) =
            read_shortcut_target_metadata(path).unwrap_or((None, None));
        let target_file_id = target_path
            .as_deref()
            .and_then(|tp| read_file_object_id(Path::new(tp)));
        return ShellItemIdentity::Shortcut {
            link_file_id: file_id,
            link_path: raw_path,
            target_file_id,
            target_path,
            arguments_hash_hex: args_hash_hex,
        };
    }
    ShellItemIdentity::filesystem(file_id, &raw_path, is_dir)
}

/// Reads the 128-bit NTFS/ReFS `FileObjectId` without hydrating OneDrive cloud placeholders.
#[must_use]
pub fn read_file_object_id(path: &Path) -> Option<FileObjectId> {
    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `dwDesiredAccess = 0` + `FILE_FLAG_OPEN_REPARSE_POINT` reads metadata only.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .ok()?;
    let owned = OwnedHandle(handle);
    let mut info = FILE_ID_INFO::default();
    let size = u32::try_from(std::mem::size_of::<FILE_ID_INFO>()).ok()?;
    // SAFETY: `owned.0` is valid and `info` is a writable `FILE_ID_INFO`.
    unsafe { GetFileInformationByHandleEx(owned.0, FileIdInfo, (&raw mut info).cast(), size) }
        .ok()?;
    Some(FileObjectId {
        volume_serial: info.VolumeSerialNumber,
        file_id_128: u128::from_le_bytes(info.FileId.Identifier),
    })
}

fn read_shortcut_target_metadata(path: &Path) -> Option<(Option<String>, Option<String>)> {
    let _com = ComApartmentGuard::init_sta().ok()?;
    let link: IShellLinkW =
        // SAFETY: Standard in-proc `ShellLink` COM object read-only load (`STGM_READ`, no `Resolve`).
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let path_w = HSTRING::from(path.as_os_str());
    // SAFETY: Loads `.lnk` read-only without probing network or mutating the shortcut file.
    unsafe { persist.Load(&path_w, STGM_READ) }.ok()?;

    let mut target_buf = vec![0u16; usize::try_from(MAX_PATH).unwrap_or(260) * 2];
    let target = {
        // SAFETY: `target_buf` is a writable UTF-16 buffer for `IShellLinkW::GetPath(SLGP_RAWPATH)`.
        let ok = unsafe {
            link.GetPath(
                &mut target_buf,
                std::ptr::null_mut(),
                u32::try_from(SLGP_RAWPATH.0).unwrap_or(4),
            )
        }
        .is_ok();
        if ok {
            let end = target_buf.iter().position(|&c| c == 0).unwrap_or(0);
            (end > 0).then(|| String::from_utf16_lossy(&target_buf[..end]))
        } else {
            None
        }
    };

    let mut args_buf = vec![0u16; 512];
    // SAFETY: `args_buf` is a writable UTF-16 buffer for `IShellLinkW::GetArguments`.
    let args_hash = unsafe { link.GetArguments(&mut args_buf) }
        .ok()
        .and_then(|()| {
            let end = args_buf.iter().position(|&c| c == 0).unwrap_or(0);
            (end > 0).then(|| {
                let s = String::from_utf16_lossy(&args_buf[..end]);
                let full = sha256_hex(s.as_bytes());
                full.chars().take(16).collect()
            })
        });
    Some((target, args_hash))
}

/// Reacquires a live Shell target from a persistent [`ShellItemIdentity`] and opens it cleanly.
///
/// For virtual Shell items (`::{CLSID}`), reacquires a fresh ephemeral PIDL via
/// `SHParseDisplayName`, executes via `ShellExecuteExW(SEE_MASK_IDLIST)`, and frees the PIDL.
pub fn reacquire_and_open_shell_identity(
    identity: &ShellItemIdentity,
    fallback_path: Option<&Path>,
) -> Result<(), PlatformError> {
    match identity {
        ShellItemIdentity::FileSystem { .. } | ShellItemIdentity::Shortcut { .. } => {
            if let Some(p) = fallback_path {
                return WindowsShellOps.open_item(p);
            }
            WindowsShellOps.open_item(Path::new(identity.resolvable_name()))
        }
        ShellItemIdentity::VirtualShell { parsing_name, .. } => {
            open_virtual_shell_parsing_name(parsing_name)
        }
    }
}

fn open_virtual_shell_parsing_name(parsing_name: &str) -> Result<(), PlatformError> {
    let _com = ComApartmentGuard::init_sta()?;
    let wide = HSTRING::from(parsing_name);
    let mut raw_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    let mut attrs = 0u32;
    // SAFETY: Reacquires a fresh ephemeral PIDL from `parsing_name`; freed on `OwnedPidl` drop.
    unsafe { SHParseDisplayName(&wide, None, &raw mut raw_pidl, 0, Some(&raw mut attrs)) }
        .map_err(|e| {
            PlatformError::OperationFailed(format!("SHParseDisplayName({parsing_name}): {e}"))
        })?;
    let pidl = OwnedPidl(raw_pidl);
    let verb = w!("open");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(std::mem::size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
        fMask: SEE_MASK_IDLIST,
        lpVerb: verb,
        lpIDList: pidl.0.cast::<c_void>(),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` references `pidl.0` and static `verb` for the duration of `ShellExecuteExW`.
    unsafe { ShellExecuteExW(&raw mut info) }.map_err(|e| {
        PlatformError::OperationFailed(format!("ShellExecuteExW({parsing_name}): {e}"))
    })
}
