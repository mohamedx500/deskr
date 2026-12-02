//! Windows Shell `IContextMenu`/`2`/`3` + Deskr menu host with disjoint IDs (`>= 0x7000`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_CANRENAME, CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu,
    IContextMenu2, IContextMenu3, ILFindLastID, ILFree, IShellFolder, SEE_MASK_UNICODE,
    SHBindToParent, SHParseDisplayName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HMENU, MENU_ITEM_FLAGS, MF_CHECKED, MF_DISABLED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TrackPopupMenuEx, WM_DRAWITEM,
    WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL,
};
use windows_core::{HSTRING, Interface, PCSTR, PCWSTR};

/// Minimum command ID reserved for Deskr menu items so Shell IDs (`1..=0x6FFF`) never collide.
pub const DESKR_MENU_ID_MIN: u16 = 0x7000;
const SHELL_MENU_ID_MAX: u32 = 0x6FFF;

/// Menu item specification for Deskr menus and submenus.
#[derive(Debug, Clone)]
pub struct DeskrMenuEntry {
    /// Command ID (`>= DESKR_MENU_ID_MIN` when part of a shell-merged menu).
    pub id: u16,
    /// Localized UTF-8 label.
    pub label: String,
    /// Render checkmark if `true`.
    pub checked: bool,
    /// Enable click interaction.
    pub enabled: bool,
    /// Render horizontal separator instead of label.
    pub is_separator: bool,
    /// Optional nested submenu entries.
    pub submenu: Vec<DeskrMenuEntry>,
}

impl DeskrMenuEntry {
    /// Creates a separator entry.
    #[must_use]
    pub fn separator() -> Self {
        Self {
            id: 0,
            label: String::new(),
            checked: false,
            enabled: true,
            is_separator: true,
            submenu: Vec::new(),
        }
    }

    /// Creates a clickable action entry.
    #[must_use]
    pub fn item(id: u16, label: impl Into<String>, checked: bool, enabled: bool) -> Self {
        Self {
            id,
            label: label.into(),
            checked,
            enabled,
            is_separator: false,
            submenu: Vec::new(),
        }
    }
}

/// Result of displaying a Shell + Deskr item context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenuOutcome {
    /// User dismissed the menu without picking a command.
    Cancelled,
    /// User picked a Deskr command ID (`>= DESKR_MENU_ID_MIN`).
    DeskrCommand(u16),
    /// User invoked a Shell command (e.g., Open, Properties, Copy).
    ShellInvoked,
    /// User selected Shell's `"rename"` verb — intercepted so Deskr runs inline rename.
    ShellRenameIntercepted,
}

enum ActiveMenu {
    V3(IContextMenu3),
    V2(IContextMenu2),
}

thread_local! {
    static ACTIVE_SHELL_MENU: RefCell<Option<ActiveMenu>> = const { RefCell::new(None) };
}

/// Forwards `WM_INITMENUPOPUP`, `WM_DRAWITEM`, `WM_MEASUREITEM`, and `WM_MENUCHAR` to active `IContextMenu2`/`3`.
pub(crate) fn try_forward_context_menu_msg(
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    if !matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    ) {
        return None;
    }
    ACTIVE_SHELL_MENU.with(|cell| {
        let borrow = cell.borrow();
        match borrow.as_ref()? {
            ActiveMenu::V3(cm3) => {
                let mut res = LRESULT(0);
                // SAFETY: `cm3` is active during modal `TrackPopupMenuEx` on this UI thread.
                if unsafe { cm3.HandleMenuMsg2(msg, wparam, lparam, Some(&raw mut res)) }.is_ok() {
                    Some(res)
                } else {
                    None
                }
            }
            ActiveMenu::V2(cm2) if msg != WM_MENUCHAR => {
                // SAFETY: `cm2` is active during modal `TrackPopupMenuEx` on this UI thread.
                if unsafe { cm2.HandleMenuMsg(msg, wparam, lparam) }.is_ok() {
                    Some(LRESULT(0))
                } else {
                    None
                }
            }
            ActiveMenu::V2(_) => None,
        }
    })
}

/// Shows a pure Deskr popup menu (for box headers, empty space, or desktop backdrop).
pub fn show_popup_menu(
    hwnd_raw: isize,
    screen_x: i32,
    screen_y: i32,
    entries: &[DeskrMenuEntry],
) -> Result<Option<u16>, PlatformError> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    // SAFETY: Allocates temporary `HMENU` destroyed before return.
    let hmenu = unsafe { CreatePopupMenu() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreatePopupMenu: {e}")))?;
    populate_menu(hmenu, entries);
    let chosen = track_menu_cmd(hwnd, hmenu, screen_x, screen_y);
    // SAFETY: Releases `hmenu` and any attached submenus.
    let _ = unsafe { DestroyMenu(hmenu) };
    Ok((chosen > 0).then_some(chosen as u16))
}

/// Shows Windows Shell `IContextMenu` merged with a `"deskr"` submenu (`>= 0x7000`).
pub fn show_item_context_menu(
    hwnd_raw: isize,
    screen_x: i32,
    screen_y: i32,
    paths: &[PathBuf],
    deskr_entries: &[DeskrMenuEntry],
    deskr_submenu_label: &str,
) -> Result<ContextMenuOutcome, PlatformError> {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let cm_opt = query_shell_context_menu(hwnd, paths).ok();
    let Some(cm) = cm_opt else {
        let id = show_popup_menu(hwnd_raw, screen_x, screen_y, deskr_entries)?;
        return Ok(id.map_or(
            ContextMenuOutcome::Cancelled,
            ContextMenuOutcome::DeskrCommand,
        ));
    };

    // SAFETY: Allocates temporary `HMENU` destroyed before return.
    let hmenu = unsafe { CreatePopupMenu() }
        .map_err(|e| PlatformError::OperationFailed(format!("CreatePopupMenu: {e}")))?;
    let flags = CMF_NORMAL | CMF_EXPLORE | if paths.len() == 1 { CMF_CANRENAME } else { 0 };
    // SAFETY: Queries shell items into ID range `1..=SHELL_MENU_ID_MAX` (`0x6FFF`).
    let qres = unsafe { cm.QueryContextMenu(hmenu, 0, 1, SHELL_MENU_ID_MAX, flags) };
    if qres.is_err() {
        // SAFETY: Releases `hmenu` on error before falling back to Deskr menu.
        let _ = unsafe { DestroyMenu(hmenu) };
        let id = show_popup_menu(hwnd_raw, screen_x, screen_y, deskr_entries)?;
        return Ok(id.map_or(
            ContextMenuOutcome::Cancelled,
            ContextMenuOutcome::DeskrCommand,
        ));
    }

    append_deskr_submenu(hmenu, deskr_submenu_label, deskr_entries);
    let _hook = ActiveMenuGuard::install(&cm);
    let chosen = track_menu_cmd(hwnd, hmenu, screen_x, screen_y);
    drop(_hook);
    let outcome = dispatch_menu_selection(hwnd, &cm, chosen);
    // SAFETY: Releases `hmenu` after menu invocation completes.
    let _ = unsafe { DestroyMenu(hmenu) };
    outcome
}

fn dispatch_menu_selection(
    hwnd: HWND,
    cm: &IContextMenu,
    chosen: u32,
) -> Result<ContextMenuOutcome, PlatformError> {
    if chosen == 0 {
        return Ok(ContextMenuOutcome::Cancelled);
    }
    if chosen >= u32::from(DESKR_MENU_ID_MIN) {
        return Ok(ContextMenuOutcome::DeskrCommand(chosen as u16));
    }
    let id_offset = chosen - 1;
    if is_rename_verb(cm, id_offset) {
        return Ok(ContextMenuOutcome::ShellRenameIntercepted);
    }
    invoke_shell_verb(hwnd, cm, id_offset)?;
    Ok(ContextMenuOutcome::ShellInvoked)
}

fn is_rename_verb(cm: &IContextMenu, id_offset: u32) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: Queries canonical Unicode verb name into stack `buf`.
    let res = unsafe {
        cm.GetCommandString(
            id_offset as usize,
            GCS_VERBW,
            None,
            windows_core::PSTR(buf.as_mut_ptr().cast()),
            buf.len() as u32,
        )
    };
    if res.is_err() {
        return false;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).eq_ignore_ascii_case("rename")
}

fn invoke_shell_verb(hwnd: HWND, cm: &IContextMenu, id_offset: u32) -> Result<(), PlatformError> {
    let info = CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE,
        hwnd,
        lpVerb: PCSTR(id_offset as usize as *const u8),
        lpVerbW: PCWSTR(id_offset as usize as *const u16),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` has valid `cbSize` and integer command offset in `lpVerb`/`lpVerbW`.
    unsafe { cm.InvokeCommand((&raw const info).cast()) }
        .map_err(|e| PlatformError::OperationFailed(format!("InvokeCommand: {e}")))
}

struct ActiveMenuGuard;

impl ActiveMenuGuard {
    fn install(cm: &IContextMenu) -> Self {
        let active = if let Ok(v3) = cm.cast::<IContextMenu3>() {
            Some(ActiveMenu::V3(v3))
        } else if let Ok(v2) = cm.cast::<IContextMenu2>() {
            Some(ActiveMenu::V2(v2))
        } else {
            None
        };
        ACTIVE_SHELL_MENU.with(|cell| *cell.borrow_mut() = active);
        Self
    }
}

impl Drop for ActiveMenuGuard {
    fn drop(&mut self) {
        ACTIVE_SHELL_MENU.with(|cell| *cell.borrow_mut() = None);
    }
}

struct PidlList(Vec<*mut ITEMIDLIST>);

impl Drop for PidlList {
    fn drop(&mut self) {
        for pidl in self.0.drain(..) {
            if !pidl.is_null() {
                // SAFETY: Frees PIDLs allocated by `SHParseDisplayName`.
                unsafe { ILFree(Some(pidl)) };
            }
        }
    }
}

fn query_shell_context_menu(hwnd: HWND, paths: &[PathBuf]) -> Result<IContextMenu, PlatformError> {
    if paths.is_empty() {
        return Err(PlatformError::OperationFailed("empty paths".into()));
    }
    let first_parent = paths[0].parent().map(Path::to_path_buf);
    if !paths
        .iter()
        .all(|p| p.parent().map(Path::to_path_buf) == first_parent)
    {
        return Err(PlatformError::OperationFailed(
            "heterogeneous parent folders fall back to Deskr menu".into(),
        ));
    }
    let mut pidls = PidlList(Vec::with_capacity(paths.len()));
    for p in paths {
        let w = HSTRING::from(p.as_os_str());
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `w` is valid UTF-16 and `pidl` receives an allocated item ID list.
        unsafe { SHParseDisplayName(&w, None, &raw mut pidl, 0, None) }
            .map_err(|e| PlatformError::OperationFailed(format!("SHParseDisplayName: {e}")))?;
        pidls.0.push(pidl);
    }
    // SAFETY: Binds parent `IShellFolder` for the first item's PIDL.
    let folder: IShellFolder = unsafe { SHBindToParent(pidls.0[0], None) }
        .map_err(|e| PlatformError::OperationFailed(format!("SHBindToParent: {e}")))?;
    let mut children: Vec<*const ITEMIDLIST> = Vec::with_capacity(pidls.0.len());
    for &full in &pidls.0 {
        // SAFETY: `ILFindLastID` returns an interior pointer inside `full` (alive until `pidls` drops).
        children.push(unsafe { ILFindLastID(full) });
    }
    // SAFETY: Queries `IContextMenu` for `children` under `folder`.
    unsafe { folder.GetUIObjectOf::<IContextMenu>(hwnd, &children, None) }
        .map_err(|e| PlatformError::OperationFailed(format!("GetUIObjectOf<IContextMenu>: {e}")))
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn append_deskr_submenu(hmenu: HMENU, label: &str, entries: &[DeskrMenuEntry]) {
    if entries.is_empty() {
        return;
    }
    // SAFETY: Appends separator to existing popup `hmenu`.
    let _ = unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null()) };
    let rest = if entries.len() >= 2 && !entries[0].is_separator && entries[1].is_separator {
        populate_menu(hmenu, &entries[..1]);
        &entries[2..]
    } else {
        entries
    };
    // SAFETY: Allocates child submenu owned by parent `hmenu`.
    let Ok(sub) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    populate_menu(sub, rest);
    let label_w = to_wide(label);
    // SAFETY: Attaches `sub` under `hmenu` (parent `DestroyMenu` owns and frees `sub`).
    let _ = unsafe { AppendMenuW(hmenu, MF_POPUP | MF_STRING, sub.0 as usize, PCWSTR(label_w.as_ptr())) };
}

fn populate_menu(hmenu: HMENU, entries: &[DeskrMenuEntry]) {
    for entry in entries {
        if entry.is_separator {
            // SAFETY: Appends menu separator.
            let _ = unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null()) };
            continue;
        }
        let label_w = to_wide(&entry.label);
        if !entry.submenu.is_empty() {
            // SAFETY: Allocates child submenu owned by parent `hmenu`.
            if let Ok(sub) = unsafe { CreatePopupMenu() } {
                populate_menu(sub, &entry.submenu);
                let flags = MF_POPUP | MF_STRING;
                let _ =
                    // SAFETY: Attaches submenu `sub` to `hmenu`.
                    unsafe { AppendMenuW(hmenu, flags, sub.0 as usize, PCWSTR(label_w.as_ptr())) };
            }
            continue;
        }
        let flags = MF_STRING
            | if entry.checked {
                MF_CHECKED
            } else {
                MENU_ITEM_FLAGS(0)
            }
            | if !entry.enabled {
                MF_GRAYED | MF_DISABLED
            } else {
                MENU_ITEM_FLAGS(0)
            };
        let id = usize::from(entry.id);
        // SAFETY: Appends menu command with valid `label_w`.
        let _ = unsafe { AppendMenuW(hmenu, flags, id, PCWSTR(label_w.as_ptr())) };
    }
}

fn track_menu_cmd(hwnd: HWND, hmenu: HMENU, screen_x: i32, screen_y: i32) -> u32 {
    // SAFETY: Releases any active mouse capture before entering modal `TrackPopupMenuEx`.
    let _ = unsafe { ReleaseCapture() };
    // SAFETY: MSDN requires `SetForegroundWindow` before `TrackPopupMenuEx`.
    let _ = unsafe { SetForegroundWindow(hwnd) };
    // SAFETY: Displays modal popup menu and returns chosen command ID (`0` if cancelled).
    let res = unsafe {
        TrackPopupMenuEx(
            hmenu,
            (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
            screen_x,
            screen_y,
            hwnd,
            None,
        )
    };
    // SAFETY: MSDN `PostMessageW(WM_NULL)` ensures clean popup dismissal.
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    res.0 as u32
}
