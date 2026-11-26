# deskr-features

## Purpose
Built-in `Feature` lifecycle contract and implementations for desktop boxes, local wallpapers, 4 core widgets (Clock, Calendar, Notes, Pomodoro), cursors, and themes.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Disabled features must not initialize memory, threads, or timers.
- Zero Win32/COM/WinRT dependencies; interacts with OS strictly via `deskr-platform` traits.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-ipc`.
- External crates: `redb`, `serde`, `serde_json`, `thiserror`.

## Verification
```powershell
cargo test -p deskr-features
cargo check -p deskr-features --target x86_64-unknown-linux-gnu
```
