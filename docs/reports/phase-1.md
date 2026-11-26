# Phase 1 Completion Report (`deskr`)

- **Date**: 2026-11-26
- **Milestone**: Phase 1: Boxes MVP (`M1.1`–`M1.5`)
- **Target Tag**: `phase-1` (`v0.1.0`)
- **Specification**: `prompt.md` (§0–§15), `ORIGINAL_REQUEST.md` (`R1`–`R7`), `docs/PLAN.md` §3 Phase 1

---

## 1. Executive Summary & Environment

Phase 1 (Boxes MVP) is complete. All core domain models, `redb` persistence with `portable.flag` redirection, tab sources (`Manual`, `FolderPortal`, `RuleBased`), 9 sort modes, instant filtering, desktop/Public Desktop inbox routing, desktop-layer window lifecycle, zero-CPU `--guard` watchdog, SID-ACL named-pipe IPC, Safe Mode, `--restore-defaults`, `deskr-anim` springs, OLE drag-and-drop, `IContextMenu` + Deskr menu, two-tier `IconCache` (`256` GPU / `512` CPU), tray icon, autostart, Control Center (`--center`) skeleton with `<= 3`-step wizard and English LTR / Arabic RTL support, runnable Phase 1 demo, and Phase 1 packaging are implemented and verified in release builds against §2 budgets.

### Local Host Environment

| Property | Value |
|---|---|
| Operating System | Windows 11 Pro 26H2 (Build `26300.9711`) |
| Architecture | `x86_64` (`x86_64-pc-windows-msvc`) |
| Display / DPI | `1920x1080 @ 96 DPI` (100% single monitor) |
| GPU | NVIDIA GeForce RTX 3060 |
| Rust Toolchain | `rustc 1.100.0 (0ef1bc386 2026-11-09)` (`edition = "2024"`) |
| Cargo Tools (Local) | `cargo-deny 0.22.0`, `cargo-cyclonedx 0.5.10`, `x86_64-unknown-linux-gnu` target |
| Packaging Tools (Local) | Windows `tar.exe`, `iexpress.exe`, PowerShell `Get-FileHash`; `wix`/`makensis` absent locally (`RSK-07`) |
| CI-Delegated Tools (`R7`) | `aarch64-pc-windows-msvc` target, `cargo-audit`, `cargo-bloat`, `WiXToolset.WiXCLI` MSI build, `ubuntu-latest` `cargo test` |

---

## 2. What Shipped (M1.1–M1.5)

| Sub-Milestone | Scope Delivered | Key Artifacts / ADRs |
|---|---|---|
| **M1.1** | Phase 1 ADRs; `Box -> Tabs -> Items` model (`FileId` + normalized path fallback, rename tracking, missing-item cleanup); named & auto snapshots; snap-to-grid/edges/boxes; Freeze; view modes; per-monitor topology layouts; `config.toml`/`motion.toml` validation & hot-reload; `RedbStore` (`.bak` backup, corrupt quarantine, `v0->v1` migration, `DebouncedPersistence >= 10s`); `portable.flag`; `proptest`, `fuzz/` targets, `layout_bench` | `ADR-0005` (`redb 5.0.0`), `ADR-0006` (SID-ACL IPC), `ADR-0007` (`256`-GPU-bitmap budget) |
| **M1.2** | Tab sources (`Manual`, `FolderPortal` via `ReadDirectoryChangesW` + `WatcherCoalescer`, `RuleBased` ext/type/pattern/date/size/boolean algebra); all 9 `SortMode`s; `InstantFilter`; desktop & Public Desktop `Inbox` rule routing; canonical `Media` (`Pictures` + `Videos`) + `Inbox` model | `crates/core/src/{rules,sort,filter,document_routing}.rs`, `crates/features/src/{portal_inbox,tab_sources,watcher_coalescer}.rs` |
| **M1.3** | Runtime desktop hierarchy attachment (`Win11RaisedProgman`, `ClassicProgman`, `Win10SplitWorkerW`); desktop-layer `WS_POPUP` windows surviving `Win+D`, Task View, virtual desktops, `TaskbarCreated` Explorer restarts, `WM_DPICHANGED`, sleep/resume, RDP, UAC; `UnboxedDesktopOverlay`; single-instance SID mutex; SID-ACL `WindowsIpcServer`/`WindowsIpcClient` (`\\.\pipe\deskr-<sid>-v1`); zero-CPU `--guard`; startup self-heal; Safe Mode (`3 crashes / 5 min`); `--restore-defaults`; rotating logs (`5 x 2 MiB`) + minidumps + PII-scrubbed diagnostics | `ADR-0008` (`UnboxedDesktopOverlay`), `crates/platform-windows/src/{ipc_server,shell_watcher,lifecycle_monitor,icon_visibility}.rs`, `crates/guard/` |
| **M1.4** | `deskr-anim` velocity-preserving springs (`MotionClock`, `SpringState`, `TweenState`, `anim_bench`); OS reduce-motion/transparency/light/dark/HC/accent/text-scale respect; `BoxAnimRegistry` (live reflow, roll-up/down, hover peek, cursor fade); `BoxInteractionState` (multi-select, rubber-band, RTL keyboard nav, `F2` inline rename); bidirectional Explorer OLE D&D (`ExecutableTile` `Move` safety, tab-hover switch, drag reorder); `IContextMenu` + Deskr menu; global hotkeys; double-click desktop toggle; `IconViewportCoordinator` + `IconWorkerPool` (`256` GPU / `512` CPU); `WindowsTrayIcon`; journaled per-user autostart; `--center` Control Center skeleton (`<= 3`-step wizard, `Boxes`, `Settings`, `en` + `ar` RTL); WARP golden tests | `crates/anim/`, `crates/ui-kit/`, `crates/center/`, `locales/{en,ar}.toml`, `crates/render-d2d/src/golden_tests.rs`, `crates/app/tests/m1_4_integration_windows.rs` |
| **M1.5** | Live `PortalInboxCoordinator` wired into `deskr.exe --host`; Arabic first-run `Inbox` (`"الوارد"`) routing alignment & immediate rescan; `IconWorkerPool` in-flight deduplication fix; `CenterWindow` `WM_DPICHANGED` resize handling; compiled-binary `e2e_phase1_windows`; runnable Phase 1 demo (`cargo xtask demo`, `scripts/demo-phase-1.ps1`); packaging (`cargo xtask package`, `scripts/package-phase-1.ps1`, `packaging/wix/deskr.wxs`, `packaging/nsis/deskr.nsi`); `docs/DESIGN.md`, `docs/ARCHITECTURE.md`, `CHANGELOG.md`, `ASSETS.md`, `docs/DEPENDENCIES.md`, and this report | `crates/app/src/host_portal.rs`, `crates/app/tests/e2e_phase1_windows.rs`, `xtask/src/{demo,demo_ipc,package,package_installer}.rs` |

---

## 3. Verification Gate Results

All local static, safety, licensing, unit/integration/E2E test, benchmark compilation, Linux cross-check, demo, packaging, and release `perf-gate` checks passed after the final code edit:

| Gate Command | Scope | Result | Measured Details |
|---|---|---|---|
| `cargo fmt --all -- --check` | All 17 workspace crates | PASS (exit `0`) | Zero formatting diffs |
| `cargo clippy --workspace --all-targets -- -D warnings` | All targets, examples, tests, benches | PASS (exit `0`) | Zero warnings (`unwrap_used`/`expect_used` denied outside tests) |
| `cargo xtask lint-deps` | DAG, `#![forbid(unsafe_code)]`, `// SAFETY:`, Win32 isolation, `<= 400` lines/file, `<= 60` lines/fn, docs hook scan | PASS (exit `0`) | Zero violations; zero in-context WinEvent hooks anywhere |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | All 17 workspace crates | PASS (exit `0`) | Zero doc warnings |
| `cargo deny check` | Advisories, bans, `MIT OR Apache-2.0` + `Unicode-3.0`, sources | PASS (exit `0`) | `advisories ok, bans ok, licenses ok, sources ok` (non-fatal proc-macro `syn v2.0.119`/`v3.0.10` duplicate notice) |
| `cargo tree -d` | Duplicate dependency audit | PASS (exit `0`) | Only build-time proc-macro `syn v2.0.119` vs `v3.0.10` (`0 B` runtime impact) |
| `cargo test --workspace --locked` | Unit, `proptest`, `fuzz_parsers`, IPC/store/portal/guard/lifecycle/WARP golden, compiled binary E2E | PASS (exit `0`) | `302` passed, `0` failed across `33` test executables (+ `15` doc-test targets) |
| `cargo bench --workspace --no-run --locked` | Workspace + `layout_bench`, `anim_bench`, `scene_bench` | PASS (exit `0`) | All 3 Criterion bench suites compiled in `--release`/bench profile |
| `cargo check -p ... --target x86_64-unknown-linux-gnu --locked` | 10 platform-agnostic crates (`core`, `anim`, `ui-kit`, `plugin-api`, `platform`, `platform-linux`, `ipc`, `features`, `plugin-host`, `center`) | PASS (exit `0`) | Zero errors or warnings |
| `cargo xtask demo` & `scripts\demo-phase-1.ps1` | Isolated `portable.flag` `--host` + IPC wizard + `FolderPortal` + 9 sorts + snapshots + `ar` RTL + targeted live checks + `--restore-defaults` | PASS (exit `0`) | Zero leftover `deskr.exe` processes, zero leftover temp dirs, `HideIcons=0` untouched |
| `cargo xtask package` | Release build + portable `.zip` + per-user installer + CycloneDX SBOM + `SHA256SUMS.txt` + unpack/install/uninstall smoke tests | PASS (exit `0`) | 4 artifacts verified in `dist/`; portable & per-user installer smoke tests clean |
| `cargo xtask perf-gate --ci` | Release `deskr.exe` size, isolated `--host` stub, headless `1000`-item anim + WARP D2D smoke | PASS (exit `0`) | `leftover_deskr_windows=0`, `leftover_temp_dirs=0`; `WinSta0\Default` live probes `SKIPPED (--ci)` |
| `cargo xtask perf-gate` | Full live release `s6_spike` suite on `WinSta0\Default` | PASS (exit `0`) | All §2/§7 budgets green; `leftover_deskr_windows=0`, `leftover_temp_dirs=0` |
| `cargo check --workspace --target aarch64-pc-windows-msvc --locked` | ARM64 cross-compile (`R7`) | CI-Delegated (`RSK-07`) | Target absent locally; configured in `.github/workflows/ci.yml` `windows-arm64` |
| `cargo audit` / `cargo bloat` | Advisory DB & crate binary size breakdown | CI-Delegated (`RSK-07`) | Tools absent locally; configured in `.github/workflows/ci.yml` `windows-x64` |

---

## 4. Measured `perf-gate` Results vs §2 Budgets

All measurements below were collected directly from `cargo xtask perf-gate` and `cargo xtask perf-gate --ci` in the final `--release` build (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, `opt-level = 3` for `core`, `anim`, `ui-kit`, `render-d2d`) with zero `EmptyWorkingSet` calls:

| §2 / §7 Budget Criterion | Target | Measured (`cargo xtask perf-gate`) | Measured (`perf-gate --ci`) | Status |
|---|---|---|---|---|
| Core executable size (stripped) | `<= 12.000 MB` (`<= 11.444 MiB`) | `2,573,312 B` (`2.573 MB` / `2.454 MiB`) | `2,573,312 B` (`2.573 MB` / `2.454 MiB`) | PASS |
| Cold / Warm launch (`deskr --host` stub) | `<= 1000.0 ms` / `<= 500.0 ms` | `12.61 ms` cold / `11.12 ms` warm med | `13.45 ms` cold / `11.45 ms` warm med | PASS |
| First box visible (`launch_probe`, 3 DComp boxes) | `<= 1000.0 ms` / `<= 500.0 ms` | `205.05 ms` cold / `181.04 ms` warm med (`184.99 ms` max) | `SKIPPED (--ci)` | PASS |
| Idle CPU (`GetProcessTimes`, 5 s) | `0.0%` (`<= 0.05%`) | `0.0000%` | `SKIPPED (--ci)` | PASS |
| Idle wakeups (`MsgWait` / PDH steady & mean) | `<= 1.0 / s` | `0/5` (`0.000/s`) / `0.000/s` steady & mean (`pdh_ok=true`) | `SKIPPED (--ci)` | PASS |
| Idle GPU (`PDH \GPU Engine`) | `0%` (`<= 0.05%`) | `0.0000%` | `SKIPPED (--ci)` | PASS |
| Idle disk write ops (`GetProcessIoCounters`) | `0` ops | `0` ops | `SKIPPED (--ci)` | PASS |
| Private Working Set (`idle_3box`) | `<= 30.0 MB` | `23,027,712 B` (`23.028 MB` / `21.961 MiB`, `WS 73.625 MiB`, `Commit 68.012 MiB`) | `SKIPPED (--ci)` | PASS |
| 144 Hz Frame CPU (`idle_3box` mean / p95) | `p95 <= 2.0 ms` | `0.504 ms` mean / `0.919 ms` p95 (`6.945 ms` max, `draw_ok=true`) | `SKIPPED (--ci)` | PASS |
| 100 surface open/close cycles | Bounded PWS (`<= 2.0 MiB` delta), `0` leaks | `14.086 -> 14.250 MiB` (`+0.164 MiB`), `3.37 ms` mean, `3.98 ms` p95, `0` leaks | `SKIPPED (--ci)` | PASS |
| 1,000-item box + `IconCache` (`512` CPU / `256` GPU) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB`, `20/20` tiles | `0.540 ms` mean / `0.715 ms` p95 (`7.835 ms` max), `512` entries (`4,145,152 B`), `143` evictions, `20/20` tiles (`0` blank), `PWS 28,413,952 B` (`28.414 MB` / `27.098 MiB`) | `ci_micro`: `0.012 ms` mean / `0.013 ms` p95, `warp_smoke_ok=true`, `PWS 9,359,360 B` (`9.359 MB`) | PASS |
| Cleanup (`leftover_deskr_windows` / `leftover_temp_dirs`) | `0` / `0` | `0` / `0` | `0` / `0` | PASS |

### Visual & Golden Verification Note (`prompt.md` §13)

Phase 1 visual invariants (Light, Dark, High-Contrast palettes, English LTR vs Arabic RTL horizontal mirroring, `96`/`144`/`192` DPI scaling, zero text-clipping overflow, and bounded `256`-GPU-bitmap viewport residency) were verified programmatically via offscreen Direct2D WARP BGRA readback tests (`crates/render-d2d/src/golden_tests.rs`, `crates/app/tests/icon_viewport_warp_windows.rs`, and `crates/app/tests/render_d2d_single_line.rs`).

---

## 5. Packaging Artifacts & Phase 1 Demo Results

### Packaging (`cargo xtask package`)

Built cleanly into `dist/` (ignored in `.gitignore`, zero tracked build artifacts in git):

| Artifact | Size | SHA-256 (`dist/SHA256SUMS.txt`) | Verification |
|---|---|---|---|
| `dist/deskr-0.1.0-windows-x64-portable.zip` | `1,208,999 B` | `07a636e3d9c5eac1223f626b041d92664ccb5f82d2c3e0bd6156f8f996aec723` | Unpacked to temp dir; `deskr.exe --host --dry-run` created `<unzip_dir>/data/` via `portable.flag` without touching `%LOCALAPPDATA%\deskr` |
| `dist/deskr-0.1.0-windows-x64-setup.exe` | `1,114,112 B` | `beea13dabefdd07097cef73def957fbe6a6f81fbd4e5bc090bc169ea50a52f3e` | Built via native non-admin Windows `iexpress.exe` per-user installer (`%LOCALAPPDATA%\Programs\deskr`, HKCU uninstall entry, `uninstall.cmd` running `deskr.exe --restore-defaults`); silent install + uninstall smoke test passed |
| `dist/deskr-0.1.0-sbom.cdx.json` | `62,537 B` | `f10cca764e6030507bb5ad5a41b35b0ae3335fb360ff3815bebf82741b5afb4e` | Generated via `cargo cyclonedx --manifest-path crates/app/Cargo.toml --describe binaries -f json --spec-version 1.5` |
| `dist/SHA256SUMS.txt` | `295 B` | — | Matches all 3 artifacts via `Get-FileHash -Algorithm SHA256` |

- **Installer Tooling Note (`RSK-07`)**: Per-user WiX v4+ (`packaging/wix/deskr.wxs`, `Scope="perUser"`) and NSIS (`packaging/nsis/deskr.nsi`, `RequestExecutionLevel user`) installer definitions are checked into the repository and wired into `xtask/src/package_installer.rs` + `.github/workflows/ci.yml` (`cargo xtask package --require-msi --skip-smoke`). Because `wix` and `makensis` are not installed on the local workstation, `cargo xtask package` automatically produced the native Windows IExpress per-user non-admin installer (`deskr-0.1.0-windows-x64-setup.exe`) and smoke-tested its silent install/uninstall lifecycle locally, while WiX `.msi` compilation runs in CI (`windows-latest`).

### Phase 1 Demo (`cargo xtask demo` & `scripts\demo-phase-1.ps1`)

Both `cargo xtask demo` and `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\demo-phase-1.ps1` completed with exit code `0`:
1. Staged an isolated `portable.flag` workspace with `hide_desktop_icons = false` (leaving real user desktop files and `HideIcons=0` untouched).
2. Verified `--version`, `--help`, and `--host --dry-run` redirected state exclusively to portable `data/`.
3. Launched live `deskr.exe --host`, connected over `\\.\pipe\deskr-<sid>-v1`, applied the first-run wizard (`Media` [`Pictures` + `Videos`] + `Inbox`), added `Manual` and live `FolderPortal` tabs, observed live file creation, cycled all 9 `SortMode`s, created and restored a snapshot, toggled Arabic (`"ar"`) locale/RTL, and shut down cleanly.
4. Executed live subsystem tests (`instant_filter`, `portal_inbox_windows`, `m1_4_integration_windows`, `lifecycle_windows`, `center_run_and_wizard_and_rtl_scenes_work`) and verified portable `deskr.redb`, `config.toml`, `journal.json`, and zero leftover processes or temp directories.

---

## 6. Architecture Decisions (`ADR-0005`–`ADR-0008`)

1. **`docs/adr/0005-embedded-store-redb.md`**: Selected pure-Rust `redb 5.0.0` (`512 KiB` cache) over SQLite (`rusqlite`) for zero C-toolchain risk on Windows ARM64 and Linux cross-checks, keeping `StateJournal` (`journal.json`) and `crash_history.json` separate for lock-free `--guard` recovery.
2. **`docs/adr/0006-per-user-ipc-framing.md`**: Standardized `\\.\pipe\deskr-<sid>-v1` with current-user SID DACL, `PIPE_REJECT_REMOTE_CLIENTS`, `[len: u32 LE][UTF-8 JSON]`, `1 MiB` frame cap, and `Hello`/`Welcome` version negotiation.
3. **`docs/adr/0007-gpu-bitmap-budget.md`**: Adopted two-tier `IconCache` (`256` GPU `ID2D1Bitmap1` entries / `4 MiB` ceiling backed by `512` CPU BGRA entries / `8 MiB`), maintaining `box-1000` PWS at `28.414 MB` (`<= 30.0 MB` budget).
4. **`docs/adr/0008-unboxed-desktop-overlay.md`**: Selected zero-injection `UnboxedDesktopOverlay` over `explorer.exe` ListView hooking so unboxed desktop icons remain accessible when desktop icons are hidden without cross-process injection (`R4`).

---

## 7. Known Issues, Pre-Phase 2 Risks & Next Steps

1. **Hardware Coverage (`RSK-09`)**: Live verification ran on a single `1920x1080 @ 96 DPI` monitor with an NVIDIA RTX 3060; multi-monitor physical mixed-DPI, integrated GPUs, and Windows 10 `22H2` `Win10SplitWorkerW` remain scheduled in `docs/QA.md` and Phase 6 hardening.
2. **CI-Delegated Checks (`RSK-07`)**: `aarch64-pc-windows-msvc` cross-compile, `cargo-audit`, `cargo-bloat`, WiX `.msi` generation, and `ubuntu-latest` `cargo test` are configured in `.github/workflows/ci.yml` for GitHub Actions execution.
3. **Mandatory Next Gate — Spike S4 (`R2`)**: Before starting Phase 2 implementation (`Box` frosted glass, dynamic wallpapers engine, cursors, themes), execute **Spike S4** (wallpaper host window compositing wallpaper -> text -> subject cut-out depth matte on one image) and publish its written ADR (`R2`).
