# deskr-platform-linux

## Purpose
Compiling Linux platform stub for `deskr-platform` traits, reserved for post-v1.0 Linux support.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Zero Win32/COM/WinRT dependencies.
- Compiled and checked on `x86_64-unknown-linux-gnu`.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-platform`.
- External crates: none.

## Verification
```powershell
cargo test -p deskr-platform-linux
cargo check -p deskr-platform-linux --target x86_64-unknown-linux-gnu
```
