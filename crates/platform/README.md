# deskr-platform

## Purpose
OS abstraction traits for desktop surfaces, icon extraction, file watching, cursor management, state journaling, autostart, and IPC transport.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Traits and platform-neutral errors only; zero Win32/COM/WinRT dependencies or implementations.
- Compiled and tested on both Windows and Linux targets.

## Dependencies
- Workspace crates: `deskr-core`.
- External crates: `thiserror`.

## Verification
```powershell
cargo test -p deskr-platform
cargo check -p deskr-platform --target x86_64-unknown-linux-gnu
```
