//! Platform trait for documented user-mode Windows personalization (`M2.4` / Phase 3).

use std::path::Path;

use deskr_core::{PersonalizationConfig, PersonalizationSnapshot, WallpaperThemeExtract};

use crate::PlatformError;

/// Per-user OS personalization manager (Theme/Accent, Taskbar, Shell_TrayWnd visibility, Desktop Icons).
pub trait PersonalizationManager: Send {
    /// Captures the user's current personalization settings before `deskr` mutates any value.
    fn capture_snapshot(&self) -> Result<PersonalizationSnapshot, PlatformError>;

    /// Applies user-mode OS theme/accent, taskbar, and desktop-icon tweaks defined in `cfg`.
    fn apply_personalization(&mut self, cfg: &PersonalizationConfig) -> Result<(), PlatformError>;

    /// Restores a previously captured [`PersonalizationSnapshot`] (including `Shell_TrayWnd` visibility).
    fn restore_snapshot(&mut self, snapshot: &PersonalizationSnapshot)
    -> Result<(), PlatformError>;

    /// Hides or shows native Windows `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` without injecting into Explorer.
    fn set_native_taskbar_hidden(&mut self, _hidden: bool) -> Result<(), PlatformError> {
        Ok(())
    }

    /// Extracts perceptual OKLab accent & light/dark theme metadata from an image file on disk.
    fn extract_wallpaper_theme(&self, _image_path: &Path) -> Result<WallpaperThemeExtract, PlatformError> {
        Err(PlatformError::Unsupported(
            "wallpaper theme extraction requires WIC backend",
        ))
    }
}
