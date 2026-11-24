# deskr-center

## Purpose
On-demand `--center` Control Center UI launched for configuration and live previews, exiting when closed so memory returns to the OS.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Communicates with `--host` exclusively over versioned `deskr-ipc` named pipes.
- Zero direct Win32/COM/WinRT imports.

## Dependencies
- Workspace crates: `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-features`, `deskr-ipc`.
- External crates: `thiserror`, `tracing`.

## Verification
```powershell
cargo test -p deskr-center
```
