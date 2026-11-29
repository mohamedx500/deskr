//! Desktop shell hierarchy, monitor topology, surface lifecycle, and session probes.

use deskr_core::{BoxId, MonitorDescriptor, RectI32};

use crate::PlatformError;

/// Detected desktop shell window hierarchy variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopTopology {
    /// Windows 11 24H2/26H2 raised `Progman` hosting both `SHELLDLL_DefView` and child `WorkerW`.
    Win11RaisedProgman,
    /// Classic `Progman` directly hosting `SHELLDLL_DefView` without a child `WorkerW`.
    ClassicProgman,
    /// Windows 10 split desktop where a top-level `WorkerW` hosts `SHELLDLL_DefView`.
    Win10SplitWorkerW,
}

/// Opaque window handle summary describing the active desktop shell hierarchy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopHierarchyInfo {
    /// Detected shell topology variant.
    pub topology: DesktopTopology,
    /// Active desktop root owner/host window handle (`Progman` or split `WorkerW`).
    pub desktop_root_hwnd: isize,
    /// Top-level `Progman` window handle.
    pub progman_hwnd: isize,
    /// `SHELLDLL_DefView` handle hosting the desktop icon list view.
    pub defview_hwnd: Option<isize>,
    /// `SysListView32` handle rendering native desktop icons.
    pub listview_hwnd: Option<isize>,
    /// Wallpaper `WorkerW` handle (child of `Progman` on Win11 26H2 or sibling on Win10).
    pub workerw_hwnd: Option<isize>,
}

/// Snapshot of current native desktop icon visibility and registry state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopIconState {
    /// `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\HideIcons` value.
    pub registry_hide_icons: Option<u32>,
    /// `SHELLSTATE.fHideIcons` flag reported by `SHGetSetSettings(SSF_HIDEICONS)`.
    pub shell_hide_icons: bool,
    /// Whether `SHELLDLL_DefView` currently has `WS_VISIBLE` (`IsWindowVisible`).
    pub defview_visible: bool,
    /// Whether `SysListView32` currently has `WS_VISIBLE` (`IsWindowVisible`).
    pub listview_visible: bool,
}

/// Classification of `WM_SETTINGCHANGE` payloads relevant to desktop boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingChangeKind {
    /// Taskbar or work-area bounds changed (`SPI_SETWORKAREA`).
    WorkArea,
    /// OS high-contrast palette toggled.
    HighContrast,
    /// OS animation / reduced-motion preference toggled.
    ReducedMotion,
    /// OS transparency effects preference toggled.
    Transparency,
    /// Light/dark theme or accent color changed (`ImmersiveColorSet`).
    Theme,
    /// Desktop wallpaper or slideshow frame changed.
    Wallpaper,
    /// Display scaling or font metrics changed.
    DpiOrScale,
    /// Any other unclassified setting broadcast.
    Other,
}

/// Platform desktop and session lifecycle events delivered asynchronously to `--host`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopLifecycleEvent {
    /// Explorer shell restarted and broadcast `TaskbarCreated`.
    TaskbarCreated,
    /// Monitor resolution, arrangement, or plug state changed (`WM_DISPLAYCHANGE`).
    DisplayChanged,
    /// System setting changed (burst-coalesced).
    SettingChanged(SettingChangeKind),
    /// A specific desktop-layer window changed monitor DPI (`WM_DPICHANGED`).
    DpiChanged {
        /// Raw native window handle.
        hwnd: isize,
        /// New effective DPI (`96` = 100%).
        dpi: u32,
        /// OS-suggested window bounds in screen pixels.
        rect_px: RectI32,
    },
    /// System is entering sleep/suspend (`PBT_APMSUSPEND`).
    PowerSuspend,
    /// System resumed from sleep (`PBT_APMRESUMEAUTOMATIC`).
    PowerResume,
    /// Interactive session locked (`WTS_SESSION_LOCK`).
    SessionLocked,
    /// Interactive session unlocked (`WTS_SESSION_UNLOCK`).
    SessionUnlocked,
    /// Remote Desktop (RDP) session state changed.
    RemoteSessionChanged {
        /// `true` when running inside a remote terminal session.
        is_remote: bool,
    },
    /// Active input desktop switched (e.g., UAC secure desktop vs `Default`).
    DesktopSwitched {
        /// `true` when the active input desktop is `Default`.
        is_default_desktop: bool,
    },
    /// Virtual desktop cloak state changed on a window.
    VirtualDesktopCloakedChanged {
        /// Raw native window handle.
        hwnd: isize,
        /// `true` when cloaked (e.g., hidden on another Virtual Desktop).
        cloaked: bool,
    },
    /// Foreground window or minimize transition completed (trigger Z-order check).
    ForegroundOrMinimizeEnded,
    /// User activity resumed (`GUID_SESSION_USER_PRESENCE` or `UserIdle`-only input wakeup).
    UserActivityResumed,
    /// Event-driven display power or OS battery-saver notification (`PBT_POWERSETTINGCHANGE`).
    PowerSettingChanged {
        /// `Some(true)` when console display is powered off, `Some(false)` when on/dimmed.
        display_off: Option<bool>,
        /// `Some(true)` when Energy Saver / Battery Saver engaged, `Some(false)` when disengaged.
        battery_saver: Option<bool>,
    },
    /// Interactive Windows session or logoff is ending (`WM_ENDSESSION`).
    SessionEnding,
}

/// Abstract host integration for desktop surfaces and icon visibility restoration.
pub trait DesktopHost {
    /// Returns the name of the active platform backend.
    fn backend_name(&self) -> &'static str;

    /// Ensures a box surface slot is registered with the host integration layer.
    fn register_box_surface(&mut self, box_id: BoxId) -> Result<(), PlatformError>;

    /// Detects the active OS desktop shell window hierarchy.
    fn detect_desktop_hierarchy(&self) -> Result<DesktopHierarchyInfo, PlatformError> {
        Err(PlatformError::Unsupported(
            "desktop hierarchy detection unavailable on this backend",
        ))
    }

    /// Reads current native desktop icon visibility without modifying OS state.
    fn desktop_icon_state(&self) -> Result<DesktopIconState, PlatformError> {
        Err(PlatformError::Unsupported(
            "desktop icon inspection unavailable on this backend",
        ))
    }

    /// Sets native desktop icon visibility via the platform's reversible mechanism.
    fn set_desktop_icons_visible(&mut self, _visible: bool) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "desktop icon visibility control unavailable on this backend",
        ))
    }
}

/// Enumerates connected physical/virtual monitors with stable IDs and DPI.
pub trait MonitorTopologyProvider {
    /// Returns all currently active monitors sorted deterministically.
    fn enumerate_monitors(&self) -> Result<Vec<MonitorDescriptor>, PlatformError>;
}

/// Surface DWM / Virtual Desktop attributes for desktop-layer windows.
pub trait DesktopSurfaceOps {
    /// Excludes or includes `hwnd` from Aero Peek (`DWMWA_EXCLUDED_FROM_PEEK`).
    fn set_excluded_from_peek(&self, hwnd: isize, excluded: bool) -> Result<(), PlatformError>;

    /// Returns whether `hwnd` resides on the currently active Virtual Desktop.
    fn is_on_current_virtual_desktop(&self, hwnd: isize) -> Result<bool, PlatformError>;

    /// Returns whether `hwnd` is currently cloaked by DWM.
    fn is_window_cloaked(&self, hwnd: isize) -> Result<bool, PlatformError>;
}

/// Probes OS session state (UAC input desktop, RDP, EcoQoS power throttling).
pub trait DesktopSessionProbe {
    /// Returns `true` if the active input desktop is `Default` (returns `Ok(false)` on UAC secure desktop).
    fn is_input_desktop_default(&self) -> Result<bool, PlatformError>;

    /// Returns `true` if the current session is a Remote Desktop (RDP) session.
    fn is_remote_session(&self) -> bool;

    /// Enables or disables OS power-throttling efficiency mode (EcoQoS) for idle states.
    fn set_efficiency_mode(&self, enabled: bool) -> Result<(), PlatformError>;
}
