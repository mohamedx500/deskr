# deskr-platform-windows

## Purpose
Windows-only platform implementation crate for Win32, COM, and WinRT integration (desktop-layer windows, icons, OLE drag-and-drop, file watching, power/display events, cursors, autostart, named-pipe ACLs).

## Boundaries
- The ONLY platform crate permitted to contain Win32/COM/WinRT calls and `unsafe` blocks.
- Every `unsafe` block must include a `// SAFETY:` justification behind a safe Rust API.
- Any `SetWinEventHook` usage must use `WINEVENT_OUTOFCONTEXT` only; no in-process or cross-process DLL/hook injection is permitted.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-platform`, `deskr-ipc`.
- External crates: `windows` (`0.62`, Windows target only).

## Verification
```powershell
cargo test -p deskr-platform-windows
```
