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

/// Startup registration mechanism active for this Deskr installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutostartBackend {
    /// Standalone/portable install backed by `HKCU\...\Run` and `StartupApproved\Run`.
    RegistryRun,
    /// Microsoft Store MSIX package backed by `Windows.ApplicationModel.StartupTask`.
    MsixStartupTask,
}

impl AutostartBackend {
    /// Stable lowercase identifier for diagnostics and Control Center DTOs.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RegistryRun => "registry_run",
            Self::MsixStartupTask => "msix_startup_task",
        }
    }
}

/// Authoritative OS startup status reconciled with Windows Task Manager -> Startup apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutostartStatus {
    /// Effective OS startup state (`true` only when registered and approved/enabled in Windows).
    pub enabled: bool,
    /// `true` when explicitly disabled by the user in Windows Task Manager / Startup Apps.
    pub disabled_by_user: bool,
    /// `true` when managed or blocked by enterprise Group Policy / MDM.
    pub disabled_by_policy: bool,
    /// Active OS startup registration backend.
    pub backend: AutostartBackend,
}

/// Manages per-user autostart registration (`HKCU\...\Run` + `StartupApproved` or MSIX `StartupTask`).
pub trait AutostartManager {
    /// Reads the existing Run entry for `name`, returning `None` if absent.
    fn read_run_entry(&self, name: &str) -> Result<Option<String>, PlatformError>;

    /// Writes `Some(command)` or deletes (`None`) the Run entry for `name`.
    fn write_run_entry(&self, name: &str, command: Option<&str>) -> Result<(), PlatformError>;

    /// Queries authoritative OS startup status including Windows Task Manager approval state.
    fn query_status(&self, name: &str) -> Result<AutostartStatus, PlatformError> {
        Ok(AutostartStatus {
            enabled: self.read_run_entry(name)?.is_some(),
            disabled_by_user: false,
            disabled_by_policy: false,
            backend: AutostartBackend::RegistryRun,
        })
    }

    /// Enables or disables Windows startup, keeping Task Manager -> Startup apps in sync.
    fn set_enabled(
        &self,
        name: &str,
        enabled: bool,
        command: Option<&str>,
    ) -> Result<AutostartStatus, PlatformError> {
        let cmd = if enabled { command } else { None };
        self.write_run_entry(name, cmd)?;
        self.query_status(name)
    }
}
