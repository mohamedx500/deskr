# deskr-core

## Purpose
Core domain models, sorting/layout/rule types, branding constants, and pure state-transition errors for `deskr` with zero OS handles or Win32 types.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Zero OS types or platform dependencies.
- Compiled and tested on both Windows and Linux targets.

## Dependencies
- Workspace crates: none.
- External crates: `serde`, `serde_json`, `thiserror`, `toml`.

## Verification
```powershell
cargo test -p deskr-core
cargo check -p deskr-core --target x86_64-unknown-linux-gnu
```
