//! Tray icon, global hotkeys, and journaled per-user autostart traits.

use deskr_core::{HotkeyAction, HotkeyChord};

use crate::PlatformError;

/// User command chosen from the system tray icon menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayCommand {
    /// Launch or focus `--center` Control Center.
    OpenControlCenter,
    /// Toggle visibility of all desktop boxes.
    ToggleBoxesVisible,
    /// Restore journaled Windows defaults (`--restore-defaults`).
    RestoreDefaults,
    /// Exit `--host` cleanly.
    ExitCleanly,
}

/// Localized labels rendered inside the system tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuLabels {
    /// `"Open Control Center"`.
    pub open_center: String,
    /// `"Show Boxes"`.
    pub show_boxes: String,
    /// `"Hide Boxes"`.
    pub hide_boxes: String,
    /// `"Restore Windows defaults"`.
    pub restore_defaults: String,
    /// `"Exit cleanly"`.
    pub exit_cleanly: String,
}

impl Default for TrayMenuLabels {
    fn default() -> Self {
        Self {
            open_center: "Open Control Center".to_owned(),
            show_boxes: "Show Boxes".to_owned(),
            hide_boxes: "Hide Boxes".to_owned(),
            restore_defaults: "Restore Windows defaults".to_owned(),
            exit_cleanly: "Exit cleanly".to_owned(),
        }
    }
}

/// Manages the resident system tray notification icon (`Shell_NotifyIconW`).
pub trait TrayHost {
    /// Updates whether boxes are currently shown (for the Show/Hide menu label).
    fn set_boxes_visible(&mut self, visible: bool) -> Result<(), PlatformError>;

    /// Updates localized menu labels (`en` / `ar`).
    fn set_labels(&mut self, labels: TrayMenuLabels) -> Result<(), PlatformError>;

    /// Re-registers the tray icon after Explorer restarts (`TaskbarCreated`).
    fn re_register(&mut self) -> Result<(), PlatformError>;
}

/// Registers and unregisters global event-driven hotkeys (`RegisterHotKey`).
pub trait HotkeyHost {
    /// Replaces active global hotkey bindings (`MOD_NOREPEAT`).
    fn register_hotkeys(
        &mut self,
        bindings: &[(HotkeyAction, HotkeyChord)],
    ) -> Result<(), PlatformError>;

    /// Unregisters all currently active global hotkeys.
    fn unregister_all(&mut self);
}

/// Manages per-user autostart registration (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).
pub trait AutostartManager {
    /// Reads the existing Run entry for `name`, returning `None` if absent.
    fn read_run_entry(&self, name: &str) -> Result<Option<String>, PlatformError>;

    /// Writes `Some(command)` or deletes (`None`) the Run entry for `name`.
    fn write_run_entry(&self, name: &str, command: Option<&str>) -> Result<(), PlatformError>;
}
