//! M1.4 Linux stubs for visual preferences, shell ops, tray, hotkeys, and autostart.

use std::path::{Path, PathBuf};

use deskr_core::{HotkeyAction, HotkeyChord};
use deskr_platform::{
    AutostartManager, HotkeyHost, OsVisualPreferences, PlatformError, ShellExecutor, ShellFileOps,
    TrayHost, TrayMenuLabels, VisualPreferencesProvider,
};

use crate::LinuxPlatformStub;

impl VisualPreferencesProvider for LinuxPlatformStub {
    fn read_visual_preferences(&self) -> OsVisualPreferences {
        OsVisualPreferences::default()
    }
}

impl ShellExecutor for LinuxPlatformStub {
    fn open_item(&self, _path: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux shell execution is post-v1.0",
        ))
    }

    fn open_with(&self, _executable: &Path, _targets: &[PathBuf]) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux shell open-with is post-v1.0",
        ))
    }
}

impl ShellFileOps for LinuxPlatformStub {
    fn copy_items(&self, _sources: &[PathBuf], _dest_dir: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("Linux file copy is post-v1.0"))
    }

    fn move_items(&self, _sources: &[PathBuf], _dest_dir: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("Linux file move is post-v1.0"))
    }

    fn create_links(&self, _sources: &[PathBuf], _dest_dir: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux link creation is post-v1.0",
        ))
    }

    fn rename_item(&self, _path: &Path, _new_name: &str) -> Result<PathBuf, PlatformError> {
        Err(PlatformError::Unsupported("Linux file rename is post-v1.0"))
    }

    fn recycle_items(&self, _paths: &[PathBuf]) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("Linux recycle bin is post-v1.0"))
    }
}

impl TrayHost for LinuxPlatformStub {
    fn set_boxes_visible(&mut self, _visible: bool) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("Linux tray host is post-v1.0"))
    }

    fn set_labels(&mut self, _labels: TrayMenuLabels) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("Linux tray host is post-v1.0"))
    }

    fn re_register(&mut self) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported("Linux tray host is post-v1.0"))
    }
}

impl HotkeyHost for LinuxPlatformStub {
    fn register_hotkeys(
        &mut self,
        _bindings: &[(HotkeyAction, HotkeyChord)],
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux global hotkeys are post-v1.0",
        ))
    }

    fn unregister_all(&mut self) {}
}

impl AutostartManager for LinuxPlatformStub {
    fn read_run_entry(&self, _name: &str) -> Result<Option<String>, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux autostart manager is post-v1.0",
        ))
    }

    fn write_run_entry(&self, _name: &str, _command: Option<&str>) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux autostart manager is post-v1.0",
        ))
    }
}
