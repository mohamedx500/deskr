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
- Phase 0 (M0.3) Spike S2 renderer comparison (`deskr-ui-kit` scene graph/design tokens/RTL mirroring, `deskr-render-d2d` Direct2D/DirectWrite + DirectComposition backend, `LayeredDibSurface` fallback, `s2_spike` 3-box 144 Hz English + Arabic RTL benchmark, `render_d2d_single_line` pixel-bounds integration test, and `docs/adr/0002-s2-renderer-selection.md`).
- Phase 0 (M0.4) Spike S3 shell icon pipeline & OLE drag-and-drop (`deskr-platform::{icons, drag_drop}`, `deskr-platform-windows::{icon_extract, ole_data_object, ole_drop_target, ole_drag_drop, process_metrics}`, `deskr-render-d2d::{bitmap, DrawOp::DrawBitmap, render_frame_deferred/commit_batch}`, `deskr-features::icon_cache` bounded O(1) LRU + `IconWorkerPool`, live `s3_spike` harness, and `docs/adr/0003-s3-icon-pipeline-and-ole-dnd.md`).
- Phase 0 (M0.5) Spike S6 honest `perf-gate` harness (`deskr-platform-windows::process_io` disk write counters, multi-mode `s6_spike` harness covering `launch-probe`, `idle-3box`, `cycles-100`, `box-1000`, and headless `--ci`, `xtask` `perf_budget`/`perf_report`/`perf_gate` with unit tests, `docs/adr/0004-s6-perf-gate-harness.md`), `docs/DEPENDENCIES.md` sync, and Phase 0 completion report (`docs/reports/phase-0.md`).

### Fixed
- Handled transient `E_PENDING` (`0x8000000A`) results in `deskr-platform-windows::icon_extract::get_image` by pumping STA messages and retrying before failing cold concurrent `IconWorkerPool` extractions.
- Hardened `s6_spike` and `xtask perf-gate`: verified rendered icon pixels against both surface and tile-card backgrounds across all 3 boxes, ensured `box-1000` scroll renders 20/20 non-blank tiles while exercising LRU eviction, propagated PDH monitor initialization/sampling errors instead of falling back to `0.0`, and enforced `pdh_wakeups_mean_per_sec`, `ci_mode` consistency, and structural/unit bounds in `perf_budget`.
