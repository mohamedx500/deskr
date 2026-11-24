# deskr-anim

## Purpose
Deterministic, allocation-free springs, easings, timelines, and interruptible tweens that preserve velocity on retargeting and emit zero frames when idle.

## Boundaries
- `#![forbid(unsafe_code)]` enforced.
- Zero OS types or allocations on per-frame paths.
- Compiled and tested on both Windows and Linux targets.

## Dependencies
- Workspace crates: none.
- External crates: none.

## Verification
```powershell
cargo test -p deskr-anim
cargo check -p deskr-anim --target x86_64-unknown-linux-gnu
```
