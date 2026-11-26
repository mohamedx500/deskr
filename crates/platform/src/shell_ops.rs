//! Shell item execution and Explorer-compatible file operation traits.

use std::path::{Path, PathBuf};

use crate::PlatformError;

/// Launches desktop files, shortcuts, and "open with" drops on executable tiles.
pub trait ShellExecutor {
    /// Opens a file, folder, or `.lnk` item using the OS shell default verb.
    fn open_item(&self, path: &Path) -> Result<(), PlatformError>;

    /// Launches `executable` passing `targets` as arguments ("drop on program tile").
    fn open_with(&self, executable: &Path, targets: &[PathBuf]) -> Result<(), PlatformError>;
}

/// Performs Explorer-safe file copy, move, shortcut creation, rename, and recycle operations.
pub trait ShellFileOps {
    /// Copies `sources` into `dest_dir` via OS file operations.
    fn copy_items(&self, sources: &[PathBuf], dest_dir: &Path) -> Result<(), PlatformError>;

    /// Moves `sources` into `dest_dir` via OS file operations.
    fn move_items(&self, sources: &[PathBuf], dest_dir: &Path) -> Result<(), PlatformError>;

    /// Creates `.lnk` shortcuts for `sources` inside `dest_dir`.
    fn create_links(&self, sources: &[PathBuf], dest_dir: &Path) -> Result<(), PlatformError>;

    /// Renames `path` to `new_name` within its parent directory and returns the new path.
    fn rename_item(&self, path: &Path, new_name: &str) -> Result<PathBuf, PlatformError>;

    /// Moves `paths` to the OS Recycle Bin / Trash cleanly.
    fn recycle_items(&self, paths: &[PathBuf]) -> Result<(), PlatformError>;
}
