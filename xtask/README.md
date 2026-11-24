# xtask

## Purpose
Workspace automation runner providing `cargo xtask run`, `cargo xtask perf-gate`, and `cargo xtask lint-deps`.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Zero direct Win32/COM/WinRT dependencies; invokes Cargo CLI and inspects repository files cleanly.

## Dependencies
- Workspace crates: none in M0.1.
- External crates: `anyhow`, `serde`, `serde_json`.

## Verification
```powershell
cargo test -p xtask
cargo xtask lint-deps
cargo xtask perf-gate
cargo xtask run -- --help
```
