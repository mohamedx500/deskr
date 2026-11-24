# Changelog

All notable changes to `deskr` are documented in this file. The format follows Keep a Changelog, and the project adheres to Semantic Versioning.

## [Unreleased]

### Added
- Phase 0 (M0.1) repository initialization on `main` with `.gitignore`, `rust-toolchain.toml`, `clippy.toml`, `LICENSE-MIT`, `LICENSE-APACHE`, and `deny.toml`.
- `docs/PLAN.md` covering Phases 0 through 6 work breakdown, 10-entry risk register, and spike schedule (S1, S2, S3, S6 in Phase 0; S4 pre-Phase 2; S5 pre-Phase 5).
- 17-crate Rust workspace (`crates/core`, `crates/anim`, `crates/ui-kit`, `crates/platform`, `crates/platform-windows`, `crates/platform-linux`, `crates/render-d2d`, `crates/features`, `crates/plugin-api`, `crates/plugin-host`, `crates/ipc`, `crates/host`, `crates/center`, `crates/guard`, `crates/worker`, `crates/app`, `xtask`) with `Cargo.lock` and per-crate `README.md` documentation.
- `xtask` CLI supporting `run`, `perf-gate` (Phase 0 release size baseline), and `lint-deps` (workspace DAG validation, `#![forbid(unsafe_code)]` enforcement, forbidden WinEvent flag checks, and Win32 import isolation).
- GitHub Actions CI workflow (`.github/workflows/ci.yml`) covering Windows x64, Windows ARM64 cross-check, and Linux platform-agnostic crate verification.
- `ASSETS.md` and `docs/DEPENDENCIES.md` provenance and dependency ledgers.
- Phase 0 (M0.2) Spike S1 desktop-layer window (`deskr-platform-windows`), R4 `WINEVENT_OUTOFCONTEXT` shell watcher, atomic `StateJournal` (`deskr-core::journal`), `deskr --guard` / `--restore-defaults` / `--host` self-heal wiring, live `s1_spike` R3 5-scenario matrix verification, and `docs/adr/0001-s1-desktop-layer-and-icon-restoration.md`.
