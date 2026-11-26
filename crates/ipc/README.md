# deskr-ipc

## Purpose
Versioned named-pipe IPC message framing and protocol contracts shared between `--host`, `--center`, `--guard`, `--worker`, and `--restore-defaults`.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Protocol definitions only; OS pipe handle ACL setup belongs in `deskr-platform-windows`.
- Compiled and tested on both Windows and Linux targets.

## Dependencies
- Workspace crates: `deskr-core`.
- External crates: `serde`, `serde_json`, `thiserror`.

## Verification
```powershell
cargo test -p deskr-ipc
cargo check -p deskr-ipc --target x86_64-unknown-linux-gnu
```
