//! Event-driven box pointer, keyboard, backdrop, hotkey, and tray input events.

use deskr_core::{BoxId, HotkeyAction};

use crate::tray_hotkeys::TrayCommand;

/// Mouse button identifier for box input events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// Primary left mouse button.
    Left,
    /// Secondary right mouse button.
    Right,
    /// Middle wheel button.
    Middle,
}

/// Snapshot of keyboard modifier keys sampled during an input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct KeyModifiers {
    /// Control key held.
    pub ctrl: bool,
    /// Shift key held.
    pub shift: bool,
    /// Alt key held.
    pub alt: bool,
}

/// Cross-platform virtual key abstraction for box keyboard navigation and inline rename.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VirtualKey {
    /// Left arrow key.
    Left,
    /// Right arrow key.
    Right,
    /// Up arrow key.
    Up,
    /// Down arrow key.
    Down,
    /// Home key.
    Home,
    /// End key.
    End,
    /// PageUp key.
    PageUp,
    /// PageDown key.
    PageDown,
    /// Enter / Return key.
    Enter,
    /// Escape key.
    Escape,
    /// F2 inline-rename key.
    F2,
    /// Delete key.
    Delete,
    /// Tab key.
    Tab,
    /// Backspace key.
    Backspace,
    /// `Ctrl+F` instant filter shortcut.
    FilterShortcut,
    /// Unmapped virtual key code.
    Other(u16),
}

/// Input, hotkey, backdrop, and tray events routed into `--host` on its UI thread.
#[derive(Debug, Clone, PartialEq)]
pub enum HostInputEvent {
    /// Pointer entered a box surface window.
    PointerEnteredBox {
        /// Target box identifier.
        box_id: BoxId,
    },
    /// Pointer left a box surface window (`WM_MOUSELEAVE`).
    PointerLeftBox {
        /// Target box identifier.
        box_id: BoxId,
    },
    /// Pointer moved inside a box surface window in local DIPs.
    PointerMovedBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Box-local X coordinate in DIPs.
        x_dip: f32,
        /// Box-local Y coordinate in DIPs.
        y_dip: f32,
        /// Virtual-screen physical pixels sampled via `ClientToScreen` at message receipt.
        screen_px: Option<(i32, i32)>,
        /// Active keyboard modifiers.
        modifiers: KeyModifiers,
    },
    /// Mouse button pressed inside a box surface window.
    MouseDownBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Pressed button.
        button: MouseButton,
        /// Box-local X coordinate in DIPs.
        x_dip: f32,
        /// Box-local Y coordinate in DIPs.
        y_dip: f32,
        /// Virtual-screen physical pixels sampled via `ClientToScreen` at message receipt.
        screen_px: Option<(i32, i32)>,
        /// Active keyboard modifiers.
        modifiers: KeyModifiers,
    },
    /// Mouse button released inside a box surface window.
    MouseUpBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Released button.
        button: MouseButton,
        /// Box-local X coordinate in DIPs.
        x_dip: f32,
        /// Box-local Y coordinate in DIPs.
        y_dip: f32,
        /// Virtual-screen physical pixels sampled via `ClientToScreen` at message receipt.
        screen_px: Option<(i32, i32)>,
        /// Active keyboard modifiers.
        modifiers: KeyModifiers,
    },
    /// Primary mouse double-click inside a box surface window.
    DoubleClickBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Box-local X coordinate in DIPs.
        x_dip: f32,
        /// Box-local Y coordinate in DIPs.
        y_dip: f32,
    },
    /// Context menu requested (`WM_RBUTTONUP` / `WM_CONTEXTMENU`) over a box.
    ContextMenuBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Box-local X coordinate in DIPs.
        x_dip: f32,
        /// Box-local Y coordinate in DIPs.
        y_dip: f32,
        /// Screen X coordinate in physical pixels.
        screen_x: i32,
        /// Screen Y coordinate in physical pixels.
        screen_y: i32,
    },
    /// Mouse wheel scrolled over a box (`delta_y > 0` scrolls up).
    WheelBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Scroll delta in DIPs.
        delta_y: f32,
    },
    /// Key pressed while a box surface has keyboard focus.
    KeyDownBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Pressed virtual key.
        key: VirtualKey,
        /// Active keyboard modifiers.
        modifiers: KeyModifiers,
    },
    /// Printable character typed (`WM_CHAR`) while a box surface has keyboard focus.
    CharBox {
        /// Target box identifier.
        box_id: BoxId,
        /// Typed Unicode scalar.
        ch: char,
    },
    /// Box surface lost keyboard focus (`WM_KILLFOCUS`).
    FocusLostBox {
        /// Target box identifier.
        box_id: BoxId,
    },
    /// Empty desktop backdrop received a left double-click (`CS_DBLCLKS`).
    BackdropDoubleClick,
    /// Empty desktop backdrop received a context-menu click.
    BackdropContextMenu {
        /// Screen X coordinate in physical pixels.
        screen_x: i32,
        /// Screen Y coordinate in physical pixels.
        screen_y: i32,
    },
    /// Desktop `F5` refresh pressed on `UnboxedDesktopOverlay` or `DesktopBackdropWindow`.
    DesktopRefreshRequested,
    /// Registered global hotkey fired (`WM_HOTKEY`).
    HotkeyTriggered(HotkeyAction),
    /// System tray icon menu command selected.
    TrayCommand(TrayCommand),
    /// Pointer moved over an unboxed desktop icon tile (or while dragging with capture).
    OverlayPointerMoved {
        /// Overlay-local X coordinate in DIPs.
        x_dip: f32,
        /// Overlay-local Y coordinate in DIPs.
        y_dip: f32,
        /// Virtual-screen physical pixels sampled via `ClientToScreen` at message receipt.
        screen_px: Option<(i32, i32)>,
    },
    /// Pointer left the unboxed desktop overlay window.
    OverlayPointerLeft,
    /// Mouse button pressed over an unboxed desktop icon tile.
    OverlayMouseDown {
        /// Pressed button.
        button: MouseButton,
        /// Overlay-local X coordinate in DIPs.
        x_dip: f32,
        /// Overlay-local Y coordinate in DIPs.
        y_dip: f32,
        /// Virtual-screen physical pixels sampled via `ClientToScreen` at message receipt.
        screen_px: Option<(i32, i32)>,
        /// Active keyboard modifiers.
        modifiers: KeyModifiers,
    },
    /// Mouse button released over the unboxed desktop overlay window (or capture lost).
    OverlayMouseUp {
        /// Released button.
        button: MouseButton,
        /// Overlay-local X coordinate in DIPs.
        x_dip: f32,
        /// Overlay-local Y coordinate in DIPs.
        y_dip: f32,
        /// Virtual-screen physical pixels (`None` when cancelled by `WM_CAPTURECHANGED`).
        screen_px: Option<(i32, i32)>,
    },
    /// Primary double-click over an unboxed desktop icon tile.
    OverlayDoubleClick {
        /// Overlay-local X coordinate in DIPs.
        x_dip: f32,
        /// Overlay-local Y coordinate in DIPs.
        y_dip: f32,
    },
    /// Context menu requested over an unboxed desktop icon tile.
    OverlayContextMenu {
        /// Overlay-local X coordinate in DIPs.
        x_dip: f32,
        /// Overlay-local Y coordinate in DIPs.
        y_dip: f32,
        /// Screen X coordinate in physical pixels.
        screen_x: i32,
        /// Screen Y coordinate in physical pixels.
        screen_y: i32,
    },
}
