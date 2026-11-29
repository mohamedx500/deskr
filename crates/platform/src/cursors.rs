//! Platform traits for per-user OS cursor management and `--worker` SVG rasterization (`M2.3`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use deskr_core::{CursorRasterJobSpec, CursorRole, CursorSnapshot};

use crate::PlatformError;

/// Per-user OS cursor scheme manager (`HKCU\Control Panel\Cursors` + `SPI_SETCURSORS` on Windows).
pub trait CursorManager: Send {
    /// Captures the user's current cursor scheme before `deskr` mutates any value.
    fn capture_snapshot(&self) -> Result<CursorSnapshot, PlatformError>;

    /// Validates all role files and applies them atomically to the per-user cursor scheme.
    fn apply_scheme(
        &mut self,
        scheme_label: &str,
        size_px: u16,
        role_files: &BTreeMap<CursorRole, PathBuf>,
    ) -> Result<(), PlatformError>;

    /// Restores a previously captured [`CursorSnapshot`] and broadcasts `SPI_SETCURSORS`.
    fn restore_snapshot(&mut self, snapshot: &CursorSnapshot) -> Result<(), PlatformError>;

    /// Executes `spec` inside a short-lived `--worker --job cursor-svg:<manifest>` child process.
    fn run_svg_raster_job(&self, spec: &CursorRasterJobSpec) -> Result<(), PlatformError>;

    /// Returns the lowercase `.exe` basename of the current foreground window (`None` if unavailable).
    fn foreground_process_name(&self) -> Option<String> {
        None
    }
}
