# ADR-0012: Linux Wayland Desktop-Layer Feasibility & Compositor Matrix

- **Status**: Accepted
- **Date**: 2026-11-30
- **Scope**: Phase 4 (`M4`) — `prompt.md` §2, §4, §12, §14

## Context

`deskr` v1.0 ships exclusively for Windows 10 22H2 and Windows 11 (`x86_64` and `aarch64`), while designing its crate boundaries from Phase 0 so a future Linux backend (`crates/platform-linux` + a portable `RendererBackend`) can be implemented without changing `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-ipc`, `deskr-features`, `deskr-center`, or `deskr-worker`. All 9 platform-agnostic crates already cross-compile cleanly against `x86_64-unknown-linux-gnu` in CI.

Before scheduling a post-v1.0 Linux backend, we must document the concrete protocol capabilities and compositor limitations on modern Wayland desktops.

## Findings & Compositor Matrix

| Capability | Wayland (`wlroots`: Sway, Hyprland, Labwc) | Wayland (KDE Plasma `KWin` 6+) | Wayland (GNOME `Mutter`) | Legacy X11 (`_NET_WM_WINDOW_TYPE_DESKTOP`) |
|---|---|---|---|---|
| Desktop-layer surface (`above wallpaper, below apps`, absent from taskbar/switcher) | Supported via `zwlr_layer_shell_v1` (`ZWLR_LAYER_SHELL_V1_LAYER_BOTTOM`) | Supported via `zwlr_layer_shell_v1` | **Unsupported natively**: GNOME `Mutter` intentionally does not implement `zwlr-layer-shell-v1`; requires either a GNOME Shell JavaScript extension or degraded normal-window fallback | Supported across EWMH window managers |
| Per-monitor fractional DPI scaling | `wp_fractional_scale_v1` + `wp_viewporter` | `wp_fractional_scale_v1` + `wp_viewporter` | `wp_fractional_scale_v1` + `wp_viewporter` | Global Xft.dpi or RandR scaling only |
| Wallpaper setting (`0` resident cost) | `wbg` / `swaybg` or `xdg-desktop-portal` (`org.freedesktop.portal.Wallpaper`) | `org.kde.plasmashell` D-Bus / portal | `org.gnome.desktop.background` GSettings / `org.freedesktop.portal.Wallpaper` | Root pixmap (`_XROOTPMAP_ID`) |
| Cursor theme application | `XCURSOR_THEME` / `XCURSOR_SIZE` + `wp_cursor_shape_v1` | `kapplymousetheme` + `XCURSOR_THEME` | `org.gnome.desktop.interface cursor-theme` GSettings | `Xcursor` root property |
| Drag-and-Drop with file managers | `wl_data_device_manager` (`text/uri-list`) | `wl_data_device_manager` (`text/uri-list`) | `wl_data_device_manager` (`text/uri-list`) | `XDND` v5 (`text/uri-list`) |
| Global hotkeys | `org.freedesktop.portal.GlobalShortcuts` (where implemented) or compositor config | `org.freedesktop.portal.GlobalShortcuts` | `org.freedesktop.portal.GlobalShortcuts` (GNOME 47+) | `XGrabKey` |
| Accessibility tree | `AccessKit` AT-SPI2 (`org.a11y.atspi`) | `AccessKit` AT-SPI2 | `AccessKit` AT-SPI2 | `AccessKit` AT-SPI2 |
| Frosted glass backdrop | Pre-blurred local wallpaper crop (`--worker`) or `ext_background_effect_v1` | `org.kde.kwin.blur` or `--worker` pre-blur | `--worker` pre-blurred local wallpaper crop | `--worker` pre-blurred local wallpaper crop |

## Decision

1. **Preserve Strict OS Trait Isolation**: Keep all Win32/COM/Direct2D code isolated inside `deskr-platform-windows` and `deskr-render-d2d`, and keep Linux `cargo check --target x86_64-unknown-linux-gnu` mandatory in CI across all 9 portable crates.
2. **Tiered Post-v1.0 Linux Target Strategy**:
   - **Tier 1 (First-class Wayland Layer-Shell)**: `wlroots` compositors (Sway, Hyprland) and KDE Plasma 6 (`KWin`), using `smithay-client-toolkit` (`zwlr_layer_shell_v1` `LAYER_BOTTOM`, `wp_fractional_scale_v1`, `wl_data_device`) + `tiny-skia` or `wgpu`/Vulkan implementing `deskr_ui_kit::RendererBackend`, Unix domain sockets (`$XDG_RUNTIME_DIR/deskr-v1.sock` `0600`) implementing `IpcServer`/`IpcClient`, `inotify` implementing `FileWatcher`, and `AccessKit` AT-SPI2 for accessibility.
   - **Tier 2 (X11 / XWayland)**: EWMH `_NET_WM_WINDOW_TYPE_DESKTOP` + `_NET_WM_STATE_BELOW` + `_NET_WM_STATE_SKIP_TASKBAR` + `_NET_WM_STATE_SKIP_PAGER`.
   - **GNOME Wayland Caveat**: Because GNOME `Mutter` rejects `zwlr-layer-shell-v1` by design, desktop-pinned surfaces on GNOME Wayland cannot sit on the true desktop layer without an opt-in companion GNOME Shell extension. When running unextended on GNOME Wayland, `deskr` would explicitly disclose this compositor limitation rather than injecting into `gnome-shell`.

## Consequences

- Zero architectural rework is needed in `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-features`, or `deskr-center` when Linux work begins post-v1.0.
- Our `M2.1` `--worker` pre-blurred wallpaper crop architecture transfers directly to Linux compositors that lack background-blur protocols.
