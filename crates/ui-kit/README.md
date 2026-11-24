# deskr-ui-kit

## Purpose
Retained scene graph, LTR/RTL layout primitives, design tokens, text requests, and backend-agnostic painting API for `deskr`.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Zero Win32/COM/WinRT types.
- Compiled and tested on both Windows and Linux targets.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-anim`.
- External crates: `thiserror`.

## Verification
```powershell
cargo test -p deskr-ui-kit
cargo check -p deskr-ui-kit --target x86_64-unknown-linux-gnu
```
