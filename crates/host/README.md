# deskr-host

## Purpose
Resident `--host` mode orchestrating desktop boxes, widgets, wallpaper host, island, tray icon, hotkeys, feature modules, and per-user named-pipe IPC.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Event-driven UI thread plus small worker pool; zero polling loops or `timeBeginPeriod`.
- Zero direct Win32/COM/WinRT imports; uses `deskr-platform` traits.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-features`, `deskr-ipc`, `deskr-plugin-api`, `deskr-plugin-host`.
- External crates: `thiserror`, `tracing`.

## Verification
```powershell
cargo test -p deskr-host
```
