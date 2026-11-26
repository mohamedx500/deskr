# Changelog

All notable changes to `deskr` are documented in this file. The format follows Keep a Changelog, and the project adheres to Semantic Versioning.

## [Unreleased]

## [0.1.0] - 2026-11-26

Phase 1: Boxes MVP (`phase-1` tag).

### Added
- **M1.1 Core Models, Persistence & Phase 1 ADRs**:
  - `ADR-0005` (`redb 5.0.0` pure-Rust embedded KV store), `ADR-0006` (SID-ACL `[len: u32 LE][UTF-8 JSON]` IPC framing on `\\.\pipe\deskr-<sid>-v1`), and `ADR-0007` (`256`-entry GPU bitmap budget with `512`-entry CPU LRU backing).
  - `deskr-core` domain model (`Box -> Tabs -> Items`, NTFS `FileId` with normalized path fallback, rename tracking, missing-item state & one-click cleanup, named & auto-before-destructive snapshots, snap-to-grid/edges/boxes, Freeze, view modes, per-monitor topology layouts, `config.toml`/`motion.toml` schema validation & hot-reload, `portable.flag` path redirection).
  - `RedbStore` with atomic `.bak` backup, corrupt quarantine recovery, `v0 -> v1` schema migration, and `DebouncedPersistence` (`>= 10s` idle coalescing).
  - Property-based `proptest` suites, `fuzz/` parser targets (`fuzz_config`, `fuzz_motion`), `crates/core/tests/fuzz_parsers.rs`, and `layout_bench` Criterion suite.
- **M1.2 Tab Sources, Sorting & Inbox Routing**:
  - `Manual`, `FolderPortal` (live `ReadDirectoryChangesW` + `WatcherCoalescer`), and `RuleBased` (extension, category, glob, date, size, boolean algebra) tab sources.
  - All 9 deterministic `SortMode`s, reusable `InstantFilter`, desktop + Public Desktop `Inbox` rule routing, and canonical `Media` (`Pictures` + `Videos`) + `Inbox` workspace model.
- **M1.3 Desktop Integration, Guard, IPC & Reliability**:
  - Runtime desktop hierarchy attachment (`Win11RaisedProgman`, `ClassicProgman`, `Win10SplitWorkerW`), desktop-layer owned `WS_POPUP` windows surviving `Win+D`, Task View, virtual desktops, `TaskbarCreated` Explorer restarts, `WM_DPICHANGED`, sleep/resume, RDP, and UAC secure desktop.
  - `ADR-0008` zero-injection `UnboxedDesktopOverlay` click-through surface.
  - Single-instance per-user mutex, SID-ACL `WindowsIpcServer`/`WindowsIpcClient`, zero-CPU `--guard` watchdog, startup self-heal, Safe Mode (`3 crashes / 5 min`), `--restore-defaults`, and rotating logs + minidumps + PII-scrubbed diagnostics.
- **M1.4 Motion, Interactions, Icon Viewport Cache, Tray & Control Center Skeleton**:
  - `deskr-anim` deterministic velocity-preserving springs (`MotionClock`, `SpringState`, `TweenState`, `anim_bench`) respecting OS reduce-motion, transparency, light/dark/high-contrast, accent, and text-scale preferences.
  - `BoxAnimRegistry` (live reflow, roll-up/down, hover peek, cursor-away fade), `BoxInteractionState` (multi-select, rubber-band, RTL keyboard nav, `F2` inline rename), bidirectional Explorer OLE D&D (`ExecutableTile` `Move` safety, tab hover switch, drag reorder), `IContextMenu` + Deskr menu, global hotkeys, and double-click desktop toggle.
  - Lazy viewport `IconViewportCoordinator` + `IconWorkerPool` (`256` GPU / `512` CPU LRU cache), `WindowsTrayIcon` (`NOTIFYICON_VERSION_4`), journaled per-user autostart, `--center` Control Center skeleton (`<= 3`-step first-run wizard, `Boxes`, `Settings`, English LTR + Arabic RTL `locales/{en,ar}.toml`), and WARP golden tests.
- **M1.5 Integration, Demo, Packaging & Documentation**:
  - Live `PortalInboxCoordinator` wired into `deskr.exe --host`, localized Arabic first-run `Inbox` alignment (`"الوارد"`), `IconWorkerPool` in-flight deduplication fix, `CenterWindow` `WM_DPICHANGED` resize handling, and compiled-binary `e2e_phase1_windows` test.
  - Isolated runnable Phase 1 demo (`cargo xtask demo` and `scripts/demo-phase-1.ps1`).
  - Portable `.zip` (`portable.flag`), per-user non-admin installer (`packaging/wix/deskr.wxs`, `packaging/nsis/deskr.nsi`, native IExpress per-user installer), CycloneDX SBOM, `SHA256SUMS.txt`, `scripts/package-phase-1.ps1`, `docs/DESIGN.md`, `docs/ARCHITECTURE.md`, and `docs/reports/phase-1.md`.

## [0.0.1-phase-0] - 2026-11-24

Phase 0: Plan, Workspace/CI/`xtask` Scaffold, and Spikes S1, S2, S3, S6 (`phase-0` tag).

### Added
- Phase 0 (M0.1) repository initialization on `main` with `.gitignore`, `rust-toolchain.toml`, `clippy.toml`, `LICENSE-MIT`, `LICENSE-APACHE`, and `deny.toml`.
- `docs/PLAN.md` covering Phases 0 through 6 work breakdown, 10-entry risk register, and spike schedule (S1, S2, S3, S6 in Phase 0; S4 pre-Phase 2; S5 pre-Phase 5).
- 17-crate Rust workspace with `Cargo.lock` and per-crate `README.md` documentation.
- `xtask` CLI supporting `run`, `perf-gate`, and `lint-deps`.
- GitHub Actions CI workflow (`.github/workflows/ci.yml`) covering Windows x64, Windows ARM64 cross-check, and Linux platform-agnostic crate verification.
- `ASSETS.md` and `docs/DEPENDENCIES.md` provenance and dependency ledgers.
- Phase 0 spikes **S1 + R3** (`ADR-0001`), **S2** (`ADR-0002`), **S3** (`ADR-0003`), **S6** (`ADR-0004`), and `docs/reports/phase-0.md`.

### Fixed
- Handled transient `E_PENDING` (`0x8000000A`) results in `deskr-platform-windows::icon_extract::get_image`.
- Hardened `s6_spike` and `xtask perf-gate` pixel/PDH/budget verification.
