# deskr-worker

## Purpose
Short-lived `--worker` process mode executing one-off heavy tasks (SVG-to-cursor rasterization, cached wallpaper pre-blur for box frosted glass) and exiting immediately.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Heavy workloads stay isolated here and never remain resident inside `--host`.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-platform`, `deskr-ipc`.
- External crates: `thiserror`, `tracing`.

## Verification
```powershell
cargo test -p deskr-worker
```
