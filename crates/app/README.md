# deskr (crates/app)

## Purpose
Single binary entrypoint dispatching `--host`, `--center`, `--guard`, `--worker`, `--restore-defaults`, and `ext new|validate|pack` commands.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Platform implementations wired strictly via `#[cfg(target_os = ...)]` adapters (`deskr-platform-windows` / `deskr-render-d2d` on Windows, `deskr-platform-linux` on Linux).

## Dependencies
- Workspace crates: `deskr-core`, `deskr-platform`, `deskr-features`, `deskr-ipc`, `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker`, plus target-gated `deskr-platform-windows` / `deskr-render-d2d` (Windows) and `deskr-platform-linux` (Linux).
- External crates: `anyhow`, `tracing`.

## Verification
```powershell
cargo test -p deskr
cargo xtask run -- --help
```
