//! Phase 2 Linux stub implementations (`CursorManager`, `WallpaperManager`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use deskr_core::{
    CursorRasterJobSpec, CursorRole, CursorSnapshot, LocalWallTime, PersonalizationConfig,
    PersonalizationSnapshot, WallpaperPosition, WallpaperSnapshot,
};
use deskr_platform::{CursorManager, PersonalizationManager, PlatformError, WallpaperManager};

use crate::LinuxPlatformStub;

impl CursorManager for LinuxPlatformStub {
    fn capture_snapshot(&self) -> Result<CursorSnapshot, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux cursor manager is post-v1.0",
        ))
    }

    fn apply_scheme(
        &mut self,
        _scheme_label: &str,
        _size_px: u16,
        _role_files: &BTreeMap<CursorRole, PathBuf>,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux cursor scheme apply is post-v1.0",
        ))
    }

    fn restore_snapshot(&mut self, _snapshot: &CursorSnapshot) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux cursor restore is post-v1.0",
        ))
    }

    fn run_svg_raster_job(&self, _spec: &CursorRasterJobSpec) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux cursor worker spawn is post-v1.0",
        ))
    }
}

impl WallpaperManager for LinuxPlatformStub {
    fn capture_snapshot(&self) -> Result<WallpaperSnapshot, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux wallpaper snapshot is post-v1.0",
        ))
    }

    fn set_wallpaper(
        &mut self,
        _monitor_id: Option<&str>,
        _image_path: &Path,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux wallpaper set is post-v1.0",
        ))
    }

    fn set_position(&mut self, _position: WallpaperPosition) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux wallpaper fit is post-v1.0",
        ))
    }

    fn set_background_color(&mut self, _rgb: u32) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux wallpaper background color is post-v1.0",
        ))
    }

    fn restore_snapshot(&mut self, _snapshot: &WallpaperSnapshot) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux wallpaper restore is post-v1.0",
        ))
    }

    fn local_wall_time(&self) -> LocalWallTime {
        LocalWallTime {
            hour: 0,
            minute: 0,
            second: 0,
        }
    }
}

impl PersonalizationManager for LinuxPlatformStub {
    fn capture_snapshot(&self) -> Result<PersonalizationSnapshot, PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux personalization snapshot is post-v1.0",
        ))
    }

    fn apply_personalization(&mut self, _cfg: &PersonalizationConfig) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux personalization apply is post-v1.0",
        ))
    }

    fn restore_snapshot(
        &mut self,
        _snapshot: &PersonalizationSnapshot,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "Linux personalization restore is post-v1.0",
        ))
    }
}
