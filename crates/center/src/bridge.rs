//! Platform-agnostic bridge traits for the `--center` Control Center UI.

use std::path::{Path, PathBuf};

use deskr_core::CursorRole;
use deskr_ipc::{IpcRequest, IpcResponse};
use deskr_platform::{OsVisualPreferences, VerifiedUpdateOutcome};
use deskr_ui_kit::{BitmapId, NativeSurfaceHandle, RendererBackend};

use crate::CenterError;

/// Window events delivered by the OS window host to `deskr-center`.
#[derive(Debug, Clone, PartialEq)]
pub enum CenterEvent {
    /// Window client area resized (`width_px`, `height_px`, `dpi`).
    Resized {
        /// Client width in physical pixels.
        width_px: u32,
        /// Client height in physical pixels.
        height_px: u32,
        /// Active window DPI.
        dpi: u32,
    },
    /// Pointer moved inside client area in DIPs.
    PointerMoved {
        /// Client X in DIPs.
        x_dip: f32,
        /// Client Y in DIPs.
        y_dip: f32,
    },
    /// Primary mouse button clicked inside client area in DIPs.
    Clicked {
        /// Client X in DIPs.
        x_dip: f32,
        /// Client Y in DIPs.
        y_dip: f32,
    },
    /// Mouse wheel scrolled (`delta_y > 0` up).
    Wheel {
        /// Vertical scroll delta in DIPs.
        delta_y: f32,
    },
    /// Local files or folders dropped onto Control Center (`WM_DROPFILES`).
    FilesDropped(Vec<PathBuf>),
    /// Printable character typed in Control Center (`M3` search / keyboard input).
    CharInput(char),
    /// Virtual key pressed in Control Center (`Tab`, `Arrows`, `Enter`, `Escape`, `Backspace`).
    KeyDown {
        /// Win32 / standard virtual-key code (`0x08` Backspace, `0x09` Tab, `0x0D` Enter, `0x1B` Esc, `0x20` Space, `0x25..=0x28` Arrows).
        vk: u16,
        /// Whether Shift was held.
        shift: bool,
    },
    /// User closed the Control Center window (exit cleanly to return memory to OS).
    Closed,
}

/// Platform UI, IPC, and clipboard bridge implemented by `deskr` (Windows) or test mocks.
pub trait CenterPlatformBridge {
    /// Creates the focusable Control Center window and returns `(handle, width_px, height_px, dpi)`.
    fn create_window(
        &mut self,
        title: &str,
        width_px: i32,
        height_px: i32,
    ) -> Result<(NativeSurfaceHandle, u32, u32, u32), CenterError>;

    /// Mutable reference to the active [`RendererBackend`].
    fn renderer_mut(&mut self) -> &mut dyn RendererBackend;

    /// Pumps and drains queued window events without blocking.
    fn drain_events(&mut self) -> Vec<CenterEvent>;

    /// Waits at `0.0%` idle CPU until input/window events arrive.
    fn wait_for_messages(&mut self, timeout_ms: u32);

    /// Probes current OS visual preferences (dark/light/high-contrast/accent/transparency/text-scale).
    fn read_visual_prefs(&self) -> OsVisualPreferences;

    /// Returns OS build string for font selection (`Segoe UI Variable` vs `Segoe UI`).
    fn os_build(&self) -> &str;

    /// Sends one synchronous IPC request to `--host`.
    fn send_ipc(&mut self, req: IpcRequest) -> Result<IpcResponse, CenterError>;

    /// Copies UTF-8 text to the OS clipboard.
    fn copy_to_clipboard(&mut self, text: &str) -> Result<(), CenterError>;

    /// Opens a native folder picker for importing a custom cursor pack (`None` if cancelled/headless).
    fn pick_cursor_pack_folder(&mut self) -> Option<String> {
        None
    }

    /// Opens a native file picker for a single cursor role override (`.cur`, `.ani`, or `.svg`).
    fn pick_cursor_file(&mut self) -> Option<String> {
        None
    }

    /// Opens a native file picker for importing a `.deskrtheme` bundle.
    fn pick_theme_bundle_file(&mut self) -> Option<String> {
        None
    }

    /// Opens a native multi-file picker for local wallpaper images.
    fn pick_wallpaper_files(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// Opens a native file picker for importing an RFC 5545 `.ics` calendar file (`M3`).
    fn pick_ics_file(&mut self) -> Option<String> {
        None
    }

    /// Decodes and registers a local image thumbnail bitmap (`None` on headless test bridges).
    fn load_image_thumbnail(
        &mut self,
        _path: &Path,
        _width_px: u32,
        _height_px: u32,
    ) -> Option<BitmapId> {
        None
    }

    /// Decodes and registers a cursor role preview bitmap (`None` on headless test bridges).
    fn load_cursor_preview(
        &mut self,
        _pack_id: &str,
        _role: CursorRole,
        _size_px: u32,
    ) -> Option<BitmapId> {
        None
    }

    /// Runs an explicit opt-in signed GitHub Releases check (zero network when `opt_in == false`).
    fn check_for_updates(
        &mut self,
        opt_in: bool,
        current_version: &str,
    ) -> Result<VerifiedUpdateOutcome, CenterError> {
        if !opt_in {
            return Ok(VerifiedUpdateOutcome::OptInDisabled);
        }
        Ok(VerifiedUpdateOutcome::UpToDate {
            current_version: current_version.to_owned(),
        })
    }
}
