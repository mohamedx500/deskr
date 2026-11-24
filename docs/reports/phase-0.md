# Phase 0 Completion Report (`deskr`)

- **Date**: 2026-11-24
- **Milestone**: Phase 0 (M0.1–M0.5): Plan, Workspace/CI/`xtask` Scaffold, and Spikes S1 (+ R3), S2, S3, S6
- **Target Tag**: `phase-0`
- **Specification**: `prompt.md` (§0–§15), `ORIGINAL_REQUEST.md` (`R1`–`R7`), `docs/PLAN.md`

---

## 1. Executive Summary & Environment

Phase 0 is complete. The 17-crate Rust workspace, `xtask` governance and release-budget harness, GitHub Actions CI workflows, dependency/asset ledgers, and all four Phase 0 architectural spikes (**S1 + R3**, **S2**, **S3**, and **S6**) have been executed in release builds with written ADRs (`docs/adr/0001`–`0004`). No Phase 1 implementation was started during Phase 0 (`R1`, `R2`).

### Local Host Baseline

| Property | Value |
|---|---|
| Operating System | Windows 11 Pro 26H2 (Build `26300.9711`) |
| Architecture | `x86_64` (`x86_64-pc-windows-msvc`) |
| Display / DPI | `1920x1080 @ 96 DPI` (100% single monitor) |
| GPU | NVIDIA GeForce RTX 3060 |
| Rust Toolchain | `rustc 1.100.0 (0ef1bc386 2026-11-09)` (`edition = "2024"`) |
| Cargo Tools (Local) | `cargo-deny 0.22.0`, `x86_64-unknown-linux-gnu` target |
| CI-Delegated Tools (`R7`) | `aarch64-pc-windows-msvc` target, `cargo-audit`, `cargo-bloat`, `ubuntu-latest` `cargo test` |

---

## 2. What Shipped (M0.1–M0.5)

- **M0.1 — Plan, Workspace, `xtask`, and CI (`9feadc6`, `b7880c6`)**:
  - `docs/PLAN.md` with Phases 0–6 work breakdown, 10-entry risk register (`RSK-01`–`RSK-10`), and spike schedule (S1/S2/S3/S6 in Phase 0; S4 pre-Phase 2; S5 pre-Phase 5).
  - 17-crate workspace (`crates/core`, `anim`, `ui-kit`, `platform`, `platform-windows`, `platform-linux`, `render-d2d`, `features`, `plugin-api`, `plugin-host`, `ipc`, `host`, `center`, `guard`, `worker`, `app`, `xtask`), `Cargo.lock`, `rust-toolchain.toml`, `clippy.toml`, `deny.toml` (`MIT OR Apache-2.0` + `Unicode-3.0`), `LICENSE-MIT`, `LICENSE-APACHE`, `ASSETS.md`, `docs/DEPENDENCIES.md`, `CHANGELOG.md`, and per-crate `README.md` files.
  - `deskr-core::brand` centralizing `PRODUCT_NAME = "deskr"`, `THEME_EXTENSION`, `EXT_EXTENSION`, and pipe naming (`R6`).
  - `xtask` CLI (`run`, `perf-gate`, `lint-deps`) enforcing crate DAG boundaries, `#![forbid(unsafe_code)]`, adjacent `// SAFETY:` comments, `<= 400` lines/file, `<= 60` lines/fn, Win32 import isolation, and zero in-context WinEvent hooks across source and `docs/`.
  - `.github/workflows/ci.yml` covering `windows-x64`, `windows-arm64`, and `linux-agnostic`.
- **M0.2 — Spike S1 + R3 Desktop Icon Restoration (`d9134da`..`c04a04c`, `ADR-0001`)**:
  - Runtime desktop hierarchy detection (`Win11RaisedProgman` vs `ClassicProgman` vs `Win10SplitWorkerW`), `WinSta0\Default` desktop attachment, owned `WS_POPUP` desktop-layer windows surviving `Win+D` and `WM_DPICHANGED`, `ShellWatcherWindow` receiving `TaskbarCreated` and `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS` events (`R4`), atomic `StateJournal` (`deskr-core::journal`), zero-CPU `deskr --guard`, startup self-heal, `--restore-defaults`, and 5/5 passing R3 restoration scenarios.
- **M0.3 — Spike S2 Renderer Selection (`e208bdc`, `2b91d44`, `ADR-0002`)**:
  - `deskr-ui-kit` scene graph, `DesignTokens` (4 px grid), and RTL mirroring (`mirror_rect`); `deskr-render-d2d` (Direct2D + DirectWrite + DirectComposition on `WS_EX_NOREDIRECTIONBITMAP`) plus `LayeredDibSurface` fallback; `s2_spike` head-to-head comparison against `tiny-skia` + `cosmic-text` and `Slint`; `render_d2d_single_line` pixel-bounds integration test.
- **M0.4 — Spike S3 Shell Icon Pipeline & OLE D&D (`b79ffd7`..`4506bc0`, `ADR-0003`)**:
  - `deskr-platform::{icons, drag_drop}`, `WindowsIconProvider` (`IShellItemImageFactory`, `FileId` rename tracking, 3-case premultiplied BGRA normalization), bounded O(1) LRU `IconCache` (`512` entries, `8 MiB`) + `IconWorkerPool`, `D2dRenderer::render_frame_deferred` + `commit_batch` + `DrawOp::DrawBitmap`, bidirectional `Explorer <-> deskr` OLE drag-and-drop (`IDropTarget`, `IDataObject`, `IDropSource`, executable-tile `Move` safety), `process_metrics` (`QueryWorkingSet`, `GetProcessTimes`, PDH GPU & Thread wakeups), and `s3_spike`.
- **M0.5 — Spike S6 `perf-gate`, Ledgers & Phase 0 Closeout (`ADR-0004`)**:
  - `deskr-platform-windows::process_io` (`GetProcessIoCounters` honest disk write counter probe) and `E_PENDING` STA retry hardening in `icon_extract.rs`.
  - Multi-mode `s6_spike` release harness (`launch-probe`, `idle-3box`, `cycles-100`, `box-1000`, headless `--ci`).
  - Pure-Rust `xtask` (`perf_budget`, `perf_report`, `perf_gate`) validating binary size, isolated `deskr --host` startup, and all §2/§7 metrics without `EmptyWorkingSet`.
  - Synced `docs/DEPENDENCIES.md` and `CHANGELOG.md`, and published `docs/adr/0004-s6-perf-gate-harness.md` plus this report.

---

## 3. Verification Gate Results

All local workspace, safety, licensing, Linux cross-check, and performance gates passed after the final Phase 0 edit:

| Gate Command | Scope | Result | Notes |
|---|---|---|---|
| `cargo fmt --all -- --check` | All 17 workspace crates | PASS (exit `0`) | Zero formatting diffs |
| `cargo clippy --workspace --all-targets -- -D warnings` | All targets, examples, tests | PASS (exit `0`) | `unwrap_used`/`expect_used` denied outside tests |
| `cargo xtask lint-deps` | DAG, `unsafe`, `// SAFETY:`, Win32 isolation, file/fn caps, docs hook scan | PASS (exit `0`) | All non-platform crates `#![forbid(unsafe_code)]`; `0` banned hook hits |
| `cargo test --workspace --locked` | Workspace unit, integration, and spike tests | PASS (exit `0`) | All workspace test targets green (`107` tests across 19 binaries) |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | All 17 workspace crates | PASS (exit `0`) | Zero doc warnings across 17 crates |
| `cargo deny check` | Advisories, bans, `MIT OR Apache-2.0` + `Unicode-3.0`, sources | PASS (exit `0`) | Non-fatal duplicate notice for build-time `syn v2.0.119`/`v3.0.10` |
| `cargo tree -d` | Duplicate dependency audit | PASS (exit `0`) | Only proc-macro `syn v2.0.119` (`tracing`/`windows`) vs `v3.0.10` (`serde`/`thiserror`) |
| `cargo check -p ... --target x86_64-unknown-linux-gnu --locked` | 9 platform-agnostic crates (`core`, `anim`, `ui-kit`, `plugin-api`, `platform`, `platform-linux`, `ipc`, `features`, `plugin-host`) | PASS (exit `0`) | Exceeds §4 requirement (`core`, `anim`, `ui-kit`, `plugin-api`) |
| `cargo xtask perf-gate --ci` | Release `deskr.exe` size, isolated `--host`, headless CPU `1000`-item anim + WARP D2D smoke | PASS (exit `0`) | Live `WinSta0\Default` & PDH checks explicitly reported `SKIPPED (--ci)` |
| `cargo xtask perf-gate` | Full live Spike S6 release suite on `WinSta0\Default` | PASS (exit `0`) | All §2/§7 budgets green; `0` leaked windows, `0` leftover temp dirs |
| `cargo check --workspace --target aarch64-pc-windows-msvc --locked` | ARM64 cross-compile (`R7`) | CI-Delegated (`RSK-07`) | Target absent locally; `0` arch-specific Rust intrinsics; verified by `ci.yml` `windows-arm64` |
| `cargo audit` / `cargo bloat` | Advisory DB & release crate size breakdown | CI-Delegated (`RSK-07`) | Tools absent locally; verified by `ci.yml` `windows-x64` (`taiki-e/install-action@v2`) |

---

## 4. Measured Results vs §2 / §7 Budgets (Spikes S1, S2, S3, S6)

All performance measurements were collected in `--release` (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, with `opt-level = 3` for `core`, `anim`, `ui-kit`, `render-d2d`) with zero `EmptyWorkingSet` or working-set trimming calls.

| §2 / §7 Budget Criterion | Target | Spike S1 + R3 | Spike S2 (Option A: D2D/DComp) | Spike S3 (60 Icons + OLE D&D) | Spike S6 (`cargo xtask perf-gate`) | Status |
|---|---|---|---|---|---|---|
| Core executable size (stripped) | `<= 12.00 MB` | — | `0.24 MiB` (`250,368 B`) | — | `250,880 B` (`0.251 MB` / `0.239 MiB`) | PASS |
| Cold / Warm launch (`deskr --host` stub) | `<= 1000 / <= 500 ms` | — | — | — | `11.25 ms` cold / `9.12 ms` warm | PASS |
| First box visible (3 DComp boxes) | `<= 1000 / <= 500 ms` | `4.84 ms` (`ULW` window) | — | — | `203.54 ms` cold / `185.95 ms` warm med (`193.98 ms` max) | PASS |
| Idle CPU (`GetProcessTimes`) | `0.0%` (`<= 0.05%`) | — | `0.000%` | `0.000%` (5 runs) | `0.0000%` (5 s idle) | PASS |
| Idle wakeups (`MsgWait` / PDH mean & steady) | `<= 1.0 / s` | — | `0` / `0.000/s` | `0` / `0.000/s` (5 runs) | `0/5` (`0.000/s`) / `0.000/s` mean & steady (`pdh_ok=true`) | PASS |
| Idle GPU (`PDH \GPU Engine`) | `0%` (`<= 0.05%`) | — | `0.000%` | `0.000%` (5 runs) | `0.0000%` | PASS |
| Idle disk write ops (`GetProcessIoCounters`) | `0` ops | — | — | — | `0` ops | PASS |
| Private Working Set (boxes-only) | `<= 30.0 MB` | — | `16.012 MB` (`WS 49.9`, `Commit 59.0`) | `20.539–21.195 MB` | `23,019,520 B` (`23.020 MB` / `21.953 MiB`, `WS 70.352`, `Commit 68.047 MiB`) | PASS |
| 144 Hz Frame CPU (`mean` / `p95`) | `<= 2.0 ms` | — | `0.591 / 1.506 ms` (3 boxes + RTL) | `0.398–0.453 / 0.810–1.107 ms` | `0.555 / 1.065 ms` (`max 6.075 ms`, `draw_ok=true`) | PASS |
| 100 surface open/close cycles | Bounded PWS, `0` leaks | — | — | — | `13.824 -> 14.160 MiB` (`+0.336 MiB`), `mean 3.52 ms`, `p95 4.62 ms`, `0` leaks | PASS |
| 1,000-item box + `IconCache` (`512`, `8 MiB`) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB`, `20/20` tiles, `evictions > 0` | — | — | — | `mean 0.653 ms`, `p95 0.887 ms`, `evictions 143`, `20/20` tiles (`0` blank), `PWS 29.168 MB` (`27.816 MiB`) | PASS |
| Headless `--ci` micro + WARP smoke | `p95 <= 2.0 ms`, `PWS <= 30.0 MB` | — | — | — | `mean 0.012 ms`, `p95 0.013 ms`, `warp_smoke_ok=true`, `PWS 9.503 MB` (`9.062 MiB`) | PASS |
| R3 Desktop Icon Restoration (5 scenarios) | 5/5 PASS, `0` lost settings | 5/5 PASS (`25.1 ms` guard, `HideIcons=0`) | — | — | Desktop files, `HideIcons=0`, Cursors untouched | PASS |
| Bidirectional OLE D&D & Arabic RTL | Native Explorer D&D + BiDi RTL | — | RTL `218.62 DIPs` | `roundtrip_ok`, `exe_tile_safe`, `shell_ok`, `com_zero` | English LTR + Arabic RTL headers rendered | PASS |

### Visual & Screenshot Evidence Note (`prompt.md` §13)

Phase 0 delivers foundation spikes rather than end-user Control Center or Desktop Box UI screens (which ship in Phase 1). Visual rendering invariants (per-pixel alpha rounded corners, zero text clipping outside bounds, Arabic RTL text shaping, and live `DirectComposition` `DrawBitmap` tile rendering) were verified programmatically via `PrintWindow` pixel inspection in `s2_spike`, `s3_spike`, `s6_spike`, and `render_d2d_single_line`.

---

## 5. Architecture Decisions & Deviations (`ADR-0001`–`ADR-0004`)

1. **`docs/adr/0001-s1-desktop-layer-and-icon-restoration.md` (S1 + R3 + R4)**:
   - **Win11 26H2 Raised `Progman` & Owned `WS_POPUP`**: Runtime hierarchy classification handles `Win11RaisedProgman` (`Progman` hosting child `SHELLDLL_DefView` + child `WorkerW`) alongside `ClassicProgman` and `Win10SplitWorkerW`, using `GWLP_HWNDPARENT` + `HWND_BOTTOM` rather than cross-process `SetParent` (`WS_CHILD`) so `WM_DPICHANGED` works cleanly.
   - **Ephemeral `ShowWindowAsync` Icon Hiding**: Approved for Phase 1 after 5/5 R3 scenarios passed cleanly (`HideIcons` registry stays `0`), backed by `StateJournal`, zero-CPU `--guard`, startup self-heal, and `--restore-defaults`.
   - **Hook Isolation (`R4`)**: `ShellWatcherWindow` uses `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS` only; `lint-deps` bans in-context WinEvent hooks across code and `docs/`.
2. **`docs/adr/0002-s2-renderer-selection.md` (S2)**:
   - **Direct2D/DirectWrite + DirectComposition (`deskr-render-d2d`) Selected**: Passed `144 Hz` (`0.591 / 1.506 ms` vs `tiny-skia` `5.118 / 7.956 ms`), `MIT OR Apache-2.0` compliance (`Slint` disqualified by `GPL-3.0-only` / `LicenseRef-Slint-*`), native Arabic RTL/BiDi, and `0.24 MiB` binary size. `deskr-center` will share `deskr-ui-kit` + `deskr-render-d2d`.
   - **Deviation from Early Assumption**: `deskr-render-d2d` declares `windows` and `windows-numerics` under `[target.'cfg(windows)'.dependencies]` alongside `deskr-platform-windows` (still forbidden in all other crates via `lint-deps`).
3. **`docs/adr/0003-s3-icon-pipeline-and-ole-dnd.md` (S3)**:
   - **Single-Commit DComp & Budgeted Icon Uploads**: `render_frame_deferred` + `commit_batch` eliminates multi-box `DComp::Commit` contention; `IconWorkerPool` + `IconCache` (`512`, `8 MiB`) caps per-frame GPU uploads (`<= 450 us`) and evicts in lockstep with `BitmapStore`.
   - **Direct `windows-core` in `deskr-platform-windows`**: Added for `#[implement]` COM `IDataObject`/`IDropTarget`/`IDropSource` wrappers.
4. **`docs/adr/0004-s6-perf-gate-harness.md` (S6)**:
   - **Two-Tier `xtask` + `s6_spike` & `--ci` Contract**: Preserves `#![forbid(unsafe_code)]` and zero Win32 crates in `xtask` while running genuine `WinSta0\Default` + PDH GPU/Thread/IO measurements locally and WARP/CPU checks with explicit `SKIPPED (--ci)` reporting on headless CI runners.
   - **`E_PENDING` STA Retry Fix**: Added `E_PENDING` (`0x8000000A`) message-pump retry in `icon_extract::get_image` discovered under concurrent `IconWorkerPool` execution.
5. **Just-in-Time Deferral of S4 and S5 (`R2`)**:
   - Per `R2` and `docs/PLAN.md`, Spike **S4** (wallpaper host + depth matte) executes immediately before Phase 2, and Spike **S5** (extension runtime selection) executes immediately before Phase 5.

---

## 6. Known Issues & Pre-Phase 1 Risks

1. **Single-Monitor / Dedicated GPU Hardware Baseline (`RSK-09`)**: Phase 0 live tests ran on a single `1920x1080 @ 96 DPI` monitor with an NVIDIA RTX 3060. Integrated GPUs (`<= 2.0 ms` frame time), physical multi-monitor mixed-DPI dragging, Virtual Desktops, and Windows 10 22H2 `Win10SplitWorkerW` remain scheduled in `docs/QA.md` and Phase 1/6 testing.
2. **R7 CI-Delegated Targets**: `aarch64-pc-windows-msvc` cross-compile, `cargo-audit`, `cargo-bloat`, and `ubuntu-latest` `cargo test` could not run locally due to absent targets/tools (`RSK-07`) and rely on `.github/workflows/ci.yml` once pushed to GitHub.
3. **`box-1000` PWS Headroom**: At `512` simultaneous `48x48` `ID2D1Bitmap1` uploads, `box-1000` reached `29.168 MB` (`27.816 MiB`) PWS against the `30.0 MB` boxes-only target. Phase 1 should evaluate a tighter default active GPU bitmap budget (e.g. `256` entries or viewport-only GPU residency) before adding Box UI chrome.
4. **Deferred Phase 1 Architecture Decisions**: Embedded store selection (`SQLite` vs Rust KV) and IPC framing (`JSON` vs binary) remain open for Phase 1 ADRs.
5. **Build-Time `syn` Duplication**: `cargo tree -d` shows `syn v2.0.119` (`tracing`/`windows`) and `syn v3.0.10` (`serde`/`thiserror`), adding zero bytes to compiled binaries.

---

## 7. Next Steps

1. Tag the verified Phase 0 commit as `phase-0`.
2. Begin **Phase 1: Boxes MVP** (`docs/PLAN.md` §3): embedded store ADR, `Box -> Tabs -> Items` persistence, `config.toml`/`motion.toml`, manual/folder-portal/rule tabs, 9 sort modes, inbox routing, named-pipe IPC (`\\.\pipe\deskr-<sid>-v1`), tray icon, `--guard` + Safe Mode integration, Control Center skeleton, and Phase 1 packaging/demo.
