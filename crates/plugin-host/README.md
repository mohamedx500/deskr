# deskr-plugin-host

## Purpose
Extension runtime host, permission gate, and resource-quota sandbox for `deskr` (script engine selected in Spike S5).

## Boundaries
- `#![forbid(unsafe_code)]` enforced unless a justified Spike S5 ADR changes this boundary.
- No direct Win32/COM/WinRT dependencies.
- Compiled and checked on both Windows and Linux targets.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-plugin-api`, `deskr-platform`.
- External crates: `thiserror`.

## Verification
```powershell
cargo test -p deskr-plugin-host
cargo check -p deskr-plugin-host --target x86_64-unknown-linux-gnu
```
