# deskr-features

## Purpose
Feature-module contract and implementations for desktop boxes, wallpapers, widgets, depth clock, island, cursors, themes, and search.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Disabled features must not initialize memory, threads, or timers.
- Zero Win32/COM/WinRT dependencies; interacts with OS strictly via `deskr-platform` traits.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-ipc`, `deskr-plugin-api`, `deskr-plugin-host`.
- External crates: `redb`, `serde`, `serde_json`, `thiserror`.

## Verification
```powershell
cargo test -p deskr-features
cargo check -p deskr-features --target x86_64-unknown-linux-gnu
```
