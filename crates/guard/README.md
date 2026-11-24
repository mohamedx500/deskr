# deskr-guard

## Purpose
Zero-CPU watchdog (`--guard`) waiting on the `--host` process handle to restore journaled desktop icon visibility, cursor scheme, wallpaper, and taskbar state if the host dies unexpectedly.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Uses `deskr-platform` traits; zero direct Win32/COM/WinRT imports.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-platform`, `deskr-ipc`.
- External crates: `thiserror`, `tracing`.

## Verification
```powershell
cargo test -p deskr-guard
```
