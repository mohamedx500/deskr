//! Native Windows 11 desktop context menu forwarding and per-user Deskr submenu integration.
//!
//! Empty-desktop right-clicks are forwarded directly to Explorer's `SHELLDLL_DefView` so the
//! native Windows 11 context menu always appears untouched. Deskr registers its own submenu:
//! - Tier 1 (Top-level Windows 11 modern menu): Sparse MSIX (`Deskr.ShellContextMenu`) +
//!   `deskr_shell_menu.dll` (`IExplorerCommand` / `IEnumExplorerCommand`) when Developer Mode
//!   is active or a trusted signed `deskr_shell_menu.msix` is present beside `deskr.exe`.
//! - Tier 2 (Standard per-user HKCU cascading submenu): `HKCU\Software\Classes\DesktopBackground\Shell\Deskr`
//!   (under `Show more options` / `Shift+Right-Click`) with zero admin/signing requirements.
//!
//! Both tiers are cleaned up unconditionally on exit, `--restore-defaults`, and `--guard` recovery.

use std::path::{Path, PathBuf};

use deskr_platform::PlatformError;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetWindowThreadProcessId, PostMessageW, SetForegroundWindow,
    WM_CONTEXTMENU,
};

use crate::desktop_hierarchy::detect_desktop_hierarchy;
use crate::reg_hkcu::{
    create_key_write, delete_tree, open_key_read, read_dword_val, write_dword_val, write_string_val,
};
use crate::shell_context_menu_sparse::{
    is_sparse_package_installed, try_register_sparse_package, unregister_sparse_package,
};

/// Default per-user HKCU cascading desktop background shell menu subtree.
pub const DEFAULT_HKCU_SHELL_ROOT: &str = r"Software\Classes\DesktopBackground\Shell\Deskr";
/// Default per-user HKCU runtime state key shared with `deskr_shell_menu.dll`.
pub const DEFAULT_STATE_ROOT: &str = r"Software\deskr\ShellMenu";
/// Sparse MSIX identity name for the Windows 11 top-level `IExplorerCommand` package.
pub const SPARSE_PACKAGE_NAME: &str = "Deskr.ShellContextMenu";
/// Win32 `ECF_SEPARATORBEFORE` command flag placing a divider above `Restore Windows defaults`.
const CMD_FLAG_SEPARATOR_BEFORE: u32 = 0x20;

/// Localized display labels for Deskr's desktop context menu submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopContextMenuLabels {
    /// Root submenu label (`"Deskr"`).
    pub root: String,
    /// Action label for creating a new Box (`"Create a Box"`).
    pub create_box: String,
    /// Dynamic label for hiding or showing Boxes (`"Hide Boxes"` / `"Show Boxes"`).
    pub toggle_boxes: String,
    /// Action label for opening Settings (`"Settings"`).
    pub settings: String,
    /// Action label for restoring Windows defaults (`"Restore Windows defaults"`).
    pub restore_defaults: String,
}

/// Forwards an empty-desktop right-click directly to Explorer's `SHELLDLL_DefView`.
///
/// Opens the genuine native Windows 11 modern desktop context menu (or classic menu when
/// `Shift` is held) at `(screen_x, screen_y)` without replacing or blocking Explorer's items.
pub fn open_native_desktop_context_menu(screen_x: i32, screen_y: i32) -> Result<(), PlatformError> {
    let hierarchy = detect_desktop_hierarchy()?;
    let defview_raw = hierarchy.defview_hwnd.ok_or_else(|| {
        PlatformError::OperationFailed("missing SHELLDLL_DefView for native desktop menu".into())
    })?;
    let defview = HWND(defview_raw as *mut std::ffi::c_void);
    let root = HWND(hierarchy.desktop_root_hwnd as *mut std::ffi::c_void);
    let mut explorer_pid = 0u32;
    // SAFETY: Queries Explorer PID owning `defview` to permit foreground focus for XAML menu.
    let _ = unsafe { GetWindowThreadProcessId(defview, Some(&raw mut explorer_pid)) };
    if explorer_pid != 0 {
        // SAFETY: Grants foreground activation right strictly to the Explorer desktop process.
        let _ = unsafe { AllowSetForegroundWindow(explorer_pid) };
    }
    // SAFETY: Brings desktop root foreground so native menu keyboard & outside-click dismissal works.
    let _ = unsafe { SetForegroundWindow(root) };
    let x16 = (screen_x as i16) as u16 as usize;
    let y16 = (screen_y as i16) as u16 as usize;
    let lparam = LPARAM(((y16 << 16) | x16) as isize);
    // SAFETY: Posts standard `WM_CONTEXTMENU` with signed screen coordinates to `SHELLDLL_DefView`.
    unsafe {
        PostMessageW(
            Some(defview),
            WM_CONTEXTMENU,
            WPARAM(defview.0 as usize),
            lparam,
        )
    }
    .map_err(|e| PlatformError::OperationFailed(format!("PostMessageW(WM_CONTEXTMENU): {e}")))
}

/// Resolves the best available Deskr icon spec (`"<path>,0"`) for Explorer context menu entries.
#[must_use]
pub fn resolve_deskr_icon_spec(exe_path: &Path) -> String {
    let mut candidates: Vec<PathBuf> = Vec::with_capacity(4);
    if let Some(dir) = exe_path.parent() {
        candidates.push(dir.join("assets").join("shell_menu").join("deskr.ico"));
        candidates.push(dir.join("deskr-center.exe"));
        if let Some(repo) = dir.parent().and_then(Path::parent) {
            candidates.push(repo.join("assets").join("shell_menu").join("deskr.ico"));
            candidates.push(repo.join(r"apps\center-ui\src-tauri\icons\icon.ico"));
        }
    }
    for path in candidates {
        if path.is_file() {
            return format!("{},0", path.display());
        }
    }
    format!("{},0", exe_path.display())
}

/// Manages per-user Deskr desktop context menu integration for a live `--host` session.
pub struct WindowsShellContextMenu {
    hkcu_shell_root: String,
    state_root: String,
    allow_sparse_msix: bool,
    sparse_attempted: bool,
    sparse_active: bool,
    last_labels: Option<DesktopContextMenuLabels>,
    last_exe_icon: Option<(PathBuf, String)>,
}

impl Default for WindowsShellContextMenu {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsShellContextMenu {
    /// Creates a production shell context menu manager targeting per-user HKCU & Sparse MSIX.
    #[must_use]
    pub fn new() -> Self {
        let build = crate::security::current_windows_build_number();
        let modern_menu_os = build == 0 || build >= deskr_core::MIN_WIN11_BUILD;
        let is_store = crate::package_identity::is_store_packaged();
        Self {
            hkcu_shell_root: DEFAULT_HKCU_SHELL_ROOT.to_owned(),
            state_root: DEFAULT_STATE_ROOT.to_owned(),
            // Full MSIX Store packages register `windows.fileExplorerContextMenus` natively;
            // Windows 10 uses the classic HKCU cascading menu without Sparse MSIX.
            allow_sparse_msix: modern_menu_os && !is_store,
            sparse_attempted: !modern_menu_os || is_store,
            sparse_active: modern_menu_os && is_store,
            last_labels: None,
            last_exe_icon: None,
        }
    }

    /// Creates an isolated test manager writing only under temporary `Software\deskr_test_*` keys.
    #[must_use]
    pub fn with_test_roots(
        hkcu_shell_root: impl Into<String>,
        state_root: impl Into<String>,
    ) -> Self {
        Self {
            hkcu_shell_root: hkcu_shell_root.into(),
            state_root: state_root.into(),
            allow_sparse_msix: false,
            sparse_attempted: true,
            sparse_active: false,
            last_labels: None,
            last_exe_icon: None,
        }
    }

    /// Registers or refreshes Deskr's desktop submenu if labels or executable paths changed.
    pub fn sync(
        &mut self,
        exe_path: &Path,
        icon_spec: &str,
        labels: &DesktopContextMenuLabels,
    ) -> Result<(), PlatformError> {
        let exe_key = (exe_path.to_path_buf(), icon_spec.to_owned());
        if self.last_labels.as_ref() == Some(labels)
            && self.last_exe_icon.as_ref() == Some(&exe_key)
        {
            return Ok(());
        }
        write_runtime_state(&self.state_root, exe_path, icon_spec, labels)?;
        if self.allow_sparse_msix && !self.sparse_attempted {
            self.sparse_attempted = true;
            self.sparse_active = try_register_sparse_package(exe_path);
        }
        if self.sparse_active {
            let _ = delete_tree(&self.hkcu_shell_root);
        } else {
            write_hkcu_cascading_menu(&self.hkcu_shell_root, exe_path, icon_spec, labels)?;
        }
        self.last_labels = Some(labels.clone());
        self.last_exe_icon = Some(exe_key);
        Ok(())
    }

    /// Refreshes labels only if Deskr's runtime state key is still active (avoids re-adding after revert).
    pub fn update_if_registered(
        &mut self,
        exe_path: &Path,
        icon_spec: &str,
        labels: &DesktopContextMenuLabels,
    ) -> Result<(), PlatformError> {
        let active = open_key_read(&self.state_root)
            .ok()
            .flatten()
            .and_then(|k| read_dword_val(k.0, "Active").ok().flatten())
            == Some(1);
        if active {
            self.sync(exe_path, icon_spec, labels)?;
        }
        Ok(())
    }

    /// Returns `true` when Tier 1 top-level Windows 11 Sparse MSIX registration is active.
    #[must_use]
    pub const fn is_sparse_package_active(&self) -> bool {
        self.sparse_active
    }

    /// Unregisters all HKCU shell entries, runtime state, and any registered Sparse MSIX package.
    pub fn unregister(&mut self) {
        let _ = delete_tree(&self.hkcu_shell_root);
        let _ = delete_tree(&self.state_root);
        if self.allow_sparse_msix && (self.sparse_active || is_sparse_package_installed()) {
            unregister_sparse_package();
        }
        self.sparse_active = false;
        self.sparse_attempted = false;
        self.last_labels = None;
        self.last_exe_icon = None;
    }
}

impl Drop for WindowsShellContextMenu {
    fn drop(&mut self) {
        self.unregister();
    }
}

/// Removes all production Deskr desktop context menu registrations (exit, `--guard`, `--restore-defaults`).
pub fn cleanup_registered_desktop_menu() {
    let _ = delete_tree(DEFAULT_HKCU_SHELL_ROOT);
    let _ = delete_tree(DEFAULT_STATE_ROOT);
    if !crate::package_identity::is_store_packaged() && is_sparse_package_installed() {
        unregister_sparse_package();
    }
}

fn write_runtime_state(
    state_root: &str,
    exe_path: &Path,
    icon_spec: &str,
    labels: &DesktopContextMenuLabels,
) -> Result<(), PlatformError> {
    let key = create_key_write(state_root)?;
    write_dword_val(key.0, "Active", 1)?;
    write_dword_val(key.0, "HostPid", std::process::id())?;
    write_string_val(key.0, "ExePath", &exe_path.to_string_lossy(), false)?;
    write_string_val(key.0, "IconPath", icon_spec, false)?;
    write_string_val(key.0, "TitleRoot", &labels.root, false)?;
    write_string_val(key.0, "TitleCreateBox", &labels.create_box, false)?;
    write_string_val(key.0, "TitleToggleBoxes", &labels.toggle_boxes, false)?;
    write_string_val(key.0, "TitleSettings", &labels.settings, false)?;
    write_string_val(
        key.0,
        "TitleRestoreDefaults",
        &labels.restore_defaults,
        false,
    )?;
    Ok(())
}

fn write_hkcu_cascading_menu(
    root_subkey: &str,
    exe_path: &Path,
    icon_spec: &str,
    labels: &DesktopContextMenuLabels,
) -> Result<(), PlatformError> {
    let root = create_key_write(root_subkey)?;
    write_string_val(root.0, "MUIVerb", &labels.root, false)?;
    write_string_val(root.0, "Icon", icon_spec, false)?;
    write_string_val(root.0, "SubCommands", "", false)?;

    let exe = exe_path.to_string_lossy();
    let items: [(&str, &str, String, Option<u32>); 4] = [
        (
            "01_create_box",
            &labels.create_box,
            format!("\"{exe}\" --desktop-action create-box"),
            None,
        ),
        (
            "02_toggle_boxes",
            &labels.toggle_boxes,
            format!("\"{exe}\" --desktop-action toggle-boxes"),
            None,
        ),
        (
            "03_settings",
            &labels.settings,
            format!("\"{exe}\" --center --tab settings"),
            None,
        ),
        (
            "04_restore_defaults",
            &labels.restore_defaults,
            format!("\"{exe}\" --restore-defaults"),
            Some(CMD_FLAG_SEPARATOR_BEFORE),
        ),
    ];
    for (id, label, cmd, flags) in items {
        let item_sub = format!(r"{root_subkey}\shell\{id}");
        let item_key = create_key_write(&item_sub)?;
        write_string_val(item_key.0, "MUIVerb", label, false)?;
        if let Some(f) = flags {
            write_dword_val(item_key.0, "CommandFlags", f)?;
        }
        let cmd_key = create_key_write(&format!(r"{item_sub}\command"))?;
        write_string_val(cmd_key.0, "", &cmd, false)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "shell_context_menu_tests.rs"]
mod tests;
