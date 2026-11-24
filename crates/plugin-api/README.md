# deskr-plugin-api

## Purpose
Semver-versioned extension API contract and manifest schema shared by built-in modules and third-party extensions.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Zero OS types or platform dependencies.
- Compiled and tested on both Windows and Linux targets.

## Dependencies
- Workspace crates: none.
- External crates: `serde`, `thiserror`.

## Verification
```powershell
cargo test -p deskr-plugin-api
cargo check -p deskr-plugin-api --target x86_64-unknown-linux-gnu
```
