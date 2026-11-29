# Phase 2 Completion Report (`deskr`)

- **Date**: 2026-11-29
- **Milestone**: Phase 2: Look & Feel — Box Appearance, Local Wallpapers, Custom Cursors & `.deskrtheme` Bundles (`M2.1`–`M2.5`)
- **Target Tag**: `phase-2` (`v0.2.0`)
- **Specification**: `prompt.md` (§0–§15), `ORIGINAL_REQUEST.md` (`R1`–`R7`), `docs/PLAN.md` §3 Phase 2

---

## 1. Executive Summary & Environment

Phase 2 (Look & Feel) is complete across all five sub-milestones (`M2.1`–`M2.5`) with **zero new third-party dependencies** (`Cargo.lock` runtime crate graph unchanged, `100%` `MIT OR Apache-2.0`). Per-box appearance and `--worker` WIC pre-blurred frosted glass (`M2.1`), the event-driven local `IDesktopWallpaper` engine with 6 mandatory auto-pause rules (`M2.2`), 17-role custom cursors with pure-Rust 4x-supersampled `--worker` SVG rasterization, opt-in `RIDEV_INPUTSINK` overlays, and opt-in out-of-context per-app foreground profiles (`M2.3`), pure-Rust `.deskrtheme` PKZIP bundles with one-click apply/revert and selective user-mode taskbar/desktop personalization (`M2.4`), and the runnable Phase 2 demo, compiled-binary E2E suite, parser fuzzers, and release `perf-gate` verification (`M2.5`) are complete and verified.

### Local Host Environment

| Property | Value |
|---|---|
| Operating System | Windows 11 Pro 26H2 (Build `26300`) |
| Architecture | `x86_64` (`x86_64-pc-windows-msvc`) |
| Display / DPI | `1920x1080 @ 96 DPI` (100% single monitor) |
| GPU | NVIDIA GeForce RTX 3060 |
| Rust Toolchain | `rustc 1.100.0` (`edition = "2024"`) |
| Cargo Tools (Local) | `cargo-deny 0.22.0`, `cargo-cyclonedx 0.5.10`, `x86_64-unknown-linux-gnu` target |
| Third-Party Dependency Delta | `0` new external crates added in Phase 2 |

---

## 2. What Shipped (`M2.1`–`M2.5`)

| Sub-Milestone | Scope Delivered | Key Artifacts / ADRs |
|---|---|---|
| **M2-S4-Doc** | Archived empirical Spike S4 research findings (`Win11 26H2` desktop window parenting, DComp Readback, cropped staging savings, `--worker` isolation) while deferring `WallpaperHostWindow` and depth-matte wallpapers post-v1.0 | `docs/adr/0009-s4-wallpaper-host-research.md` |
| **M2.1** | Per-box custom surface color, active & cursor-away opacity, title font family & size (`8..=32 DIP`), title visibility (`Always`, `Mouseover`, `Never`, `InTabMode`), and cached `--worker` WIC pre-blurred wallpaper frosted-glass backdrop | `crates/core/src/{appearance,preblur,preblur_blur}.rs`, `crates/platform-windows/src/wic_preblur.rs`, `crates/center/src/views_boxes_appearance.rs` |
| **M2.2** | Event-driven local `IDesktopWallpaper` engine (`Disabled`, `StaticPerMonitor`, `Slideshow` [`IntervalSecs`, `TimeOfDayHours`, `OnLogin`, deterministic shuffle], `DayNight`), `0` resident wallpaper RAM/GPU, local folder/file/`WM_DROPFILES`/`IFileOpenDialog` import, 6 auto-pause rules (`fullscreen`, `covered_desktop`, `battery_saver`, `screen_off_or_locked`, `remote_session`, `user_idle` with `GUID_SESSION_USER_PRESENCE` + `RIDEV_INPUTSINK` resume and `0` timers while paused), transactional `journal.json` multi-path restore, and localized `Wallpapers` tab (`en` + `ar` RTL) | `crates/core/src/wallpaper.rs`, `crates/features/src/{wallpaper_engine,wallpaper_engine_sources}.rs`, `crates/platform-windows/src/{wallpaper_manager,wallpaper_pause_probe,raw_input_coord}.rs`, `crates/center/src/{views_wallpapers,actions_wallpaper}.rs` |
| **M2.3** | All 17 Windows cursor roles (`Arrow`..`Person`), memory-safe `.cur`/`.ani` validator + multi-DPI 32bpp DIB `.cur` encoder, pure-Rust 4x-supersampled SVG cursor rasterizer in `--worker --job cursor-svg:<manifest>`, built-in `deskr_vector` pack + pack import/export + per-role overrides, opt-in per-app cursor profiles (`WINEVENT_OUTOFCONTEXT`), `LoadCursorFromFileW` pre-flight check, 6-path `HKCU\Control Panel\Cursors` restore, opt-in `RIDEV_INPUTSINK` click-ripple & spotlight (`0` windows/timers when off), and localized `Cursors` tab (`en` + `ar` RTL) | `ADR-0011`, `crates/core/src/{cursors,cursor_format,cursor_svg,cursor_builtin,cursor_profiles}.rs`, `crates/platform-windows/src/{cursor_manager,cursor_overlay,reg_hkcu}.rs`, `crates/features/src/{cursor_engine,cursor_packs}.rs`, `crates/app/tests/cursors_windows.rs` |
| **M2.4** | Pure-Rust memory-safe PKZIP Stored `.deskrtheme` reader/writer with IEEE CRC-32 + zip-bomb/traversal protection + custom cursor-pack bundling, 3 built-in themes (`fluent_calm`, `slate_dark`, `paper_light`), one-click apply & per-box revert, selective user-mode personalization (`TaskbarAl`, `ABM_SETSTATE`, `EnableTransparency`, `Desktop\IconSize`, `WindowMetrics\IconSpacing`) with per-field dirty tracking & multi-path restore, parser fuzzers, and localized `Themes` tab (`en` + `ar` RTL) | `ADR-0010`, `crates/core/src/{zip_store,themes,personalization}.rs`, `crates/features/src/{theme_engine,theme_bundle_io}.rs`, `crates/platform-windows/src/personalization_manager.rs`, `fuzz/fuzz_targets/fuzz_{preblur,cursor,svg_cursor,theme}.rs`, `crates/app/tests/themes_windows.rs` |
| **M2.5** | Compiled-binary Phase 2 E2E suite (`e2e_phase2_windows`), runnable Phase 2 demo (`cargo xtask demo`, `scripts/demo-phase-2.ps1`), 200% `text_scale_factor` scroll & WCAG `>= 4.5:1` contrast verification across all 5 active Control Center tabs (`en` + `ar` RTL), release `perf-gate` verification, updated `docs/ARCHITECTURE.md`, `docs/DESIGN.md`, `docs/PLAN.md`, `CHANGELOG.md`, and this report | `crates/app/tests/e2e_phase2_windows.rs`, `xtask/src/{demo,demo_ipc}.rs`, `scripts/demo-phase-2.ps1`, `docs/reports/phase-2.md` |

---

## 3. Verification Gate Results

All local static, safety, licensing, documentation, unit/integration/E2E test, benchmark compilation, Linux cross-check, demo, and release `perf-gate` checks passed:

| Gate Command | Scope | Result | Measured Details |
|---|---|---|---|
| `cargo fmt --all -- --check` | All 15 active workspace crates | PASS (exit `0`) | Zero formatting diffs |
| `cargo clippy --workspace --all-targets -- -D warnings` | All targets, examples, tests, benches | PASS (exit `0`) | Zero warnings (`unwrap_used`/`expect_used` denied outside tests) |
| `cargo xtask lint-deps` | DAG, `#![forbid(unsafe_code)]`, `// SAFETY:`, Win32 isolation, `<= 400` lines/file, `<= 60` lines/fn, docs hook scan | PASS (exit `0`) | Zero violations; zero in-context WinEvent hooks anywhere |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` | All 15 workspace crates | PASS (exit `0`) | Zero doc warnings |
| `cargo deny check` | Advisories, bans, `MIT OR Apache-2.0` + `Unicode-3.0`, sources | PASS (exit `0`) | `advisories ok, bans ok, licenses ok, sources ok` |
| `cargo check -p ... --target x86_64-unknown-linux-gnu --locked` | 8 platform-agnostic crates (`core`, `anim`, `ui-kit`, `platform`, `platform-linux`, `ipc`, `features`, `center`) | PASS (exit `0`) | Zero errors or warnings |
| `cargo test --workspace --locked` | Unit, `proptest`, `fuzz_parsers`, IPC/store/portal/guard/cursors/themes/lifecycle/WARP golden, compiled binary Phase 1 & Phase 2 E2E | PASS (exit `0`) | `371` passed, `0` failed across `47` test suites |
| `cargo bench --workspace --no-run --locked` | Workspace + `layout_bench`, `anim_bench`, `scene_bench` | PASS (exit `0`) | All 3 Criterion bench suites compiled cleanly |
| `scripts\demo-phase-2.ps1` (`cargo xtask demo`) | Isolated `portable.flag` `--host` + wizard + box appearance + local wallpaper import + `slate_dark` theme + `--worker` SVG cursors + pack/theme export + one-click revert + default cursor restore + live subsystem tests | PASS (exit `0`) | Zero leftover processes or temp dirs; live user wallpaper/cursors/taskbar untouched (`%LOCALAPPDATA%\deskr\logs\deskr.log` unchanged at `59` lines) |
| `cargo xtask perf-gate --ci` | Release `deskr.exe` size, isolated `--host` stub, headless `1000`-item anim + WARP D2D smoke | PASS (exit `0`) | `leftover_deskr_windows=0`, `leftover_temp_dirs=0` |
| `cargo xtask perf-gate` | Full live release `s6_spike` suite on `WinSta0\Default` | PASS (exit `0`) | All §2/§7 budgets green; `leftover_deskr_windows=0`, `leftover_temp_dirs=0` |

---

## 4. Measured `perf-gate` Results vs §2 Budgets

All measurements below were collected directly from `cargo xtask perf-gate` and `cargo xtask perf-gate --ci` in the `--release` build with zero `EmptyWorkingSet` calls:

| §2 / §7 Budget Criterion | Target | Measured (`cargo xtask perf-gate`) | Measured (`perf-gate --ci`) | Status |
|---|---|---|---|---|
| Core executable size (stripped) | `<= 12.000 MB` (`<= 11.444 MiB`) | `3,438,592 B` (`3.439 MB` / `3.279 MiB`) | `3,438,592 B` (`3.439 MB` / `3.279 MiB`) | PASS |
| Cold / Warm launch (`deskr --host` stub) | `<= 1000.0 ms` / `<= 500.0 ms` | `12.04 ms` cold / `11.04 ms` warm med | `12.79 ms` cold / `10.88 ms` warm med | PASS |
| First box visible (`launch_probe`, 3 DComp boxes) | `<= 1000.0 ms` / `<= 500.0 ms` | `338.66 ms` cold / `195.20 ms` warm med (`200.94 ms` max) | `SKIPPED (--ci)` | PASS |
| Idle CPU (`GetProcessTimes`, 5 s) | `0.0%` (`<= 0.05%`) | `0.0000%` | `SKIPPED (--ci)` | PASS |
| Idle wakeups (`MsgWait` / PDH steady & mean) | `<= 1.0 / s` | `0/5` (`0.000/s`) / `0.000/s` steady & mean (`pdh_ok=true`) | `SKIPPED (--ci)` | PASS |
| Idle GPU (`PDH \GPU Engine`) | `0%` (`<= 0.05%`) | `0.0000%` | `SKIPPED (--ci)` | PASS |
| Idle disk write ops (`GetProcessIoCounters`) | `0` ops | `0` ops | `SKIPPED (--ci)` | PASS |
| Private Working Set (`idle_3box`, Look & Feel off/idle) | `<= 30.0 MB` (`<= 35.0 MB` with static wallpaper) | `23,126,016 B` (`23.126 MB` / `22.055 MiB`, `WS 70.512 MiB`, `Commit 68.824 MiB`) | `SKIPPED (--ci)` | PASS |
| 144 Hz Frame CPU (`idle_3box` mean / p95) | `p95 <= 2.0 ms` | `0.818 ms` mean / `1.955 ms` p95 (`10.832 ms` max, `draw_ok=true`) | `SKIPPED (--ci)` | PASS |
| 100 surface open/close cycles | Bounded PWS (`<= 2.0 MiB` delta), `0` leaks | `13.906 -> 14.168 MiB` (`+0.262 MiB`), `3.01 ms` mean, `3.47 ms` p95, `0` leaks | `SKIPPED (--ci)` | PASS |
| 1,000-item box + `IconCache` (`512` CPU / `256` GPU) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB`, `20/20` tiles | `0.682 ms` mean / `1.287 ms` p95 (`9.167 ms` max), `512` entries (`4,145,152 B`), `143` evictions, `20/20` tiles (`0` blank), `PWS 28,749,824 B` (`28.750 MB` / `27.418 MiB`) | `ci_micro`: `0.013 ms` mean / `0.018 ms` p95, `warp_smoke_ok=true`, `PWS 9,388,032 B` (`9.388 MB`) | PASS |
| Cleanup (`leftover_deskr_windows` / `leftover_temp_dirs`) | `0` / `0` | `0` / `0` | `0` / `0` | PASS |

---

## 5. Architecture Decisions (`ADR-0009`–`ADR-0011`)

1. **`docs/adr/0009-s4-wallpaper-host-research.md`**: Documented empirical Spike S4 benchmarks and selected native OS `IDesktopWallpaper` (`0` resident wallpaper RAM/GPU in `--host`) for v1.0 while preserving custom compositor research for post-v1.0 evaluation.
2. **`docs/adr/0010-system-personalization-and-mod-interop.md`**: Standardized user-mode `HKCU` + `SHAppBarMessage(ABM_SETSTATE)` taskbar/desktop personalization with selective per-field `journal.json` capture and restore, avoiding undocumented Explorer patching (`R4`).
3. **`docs/adr/0011-per-app-cursor-profiles.md`**: Standardized opt-in per-application cursor pack switching via out-of-context foreground window events (`WINEVENT_OUTOFCONTEXT`) + `QueryFullProcessImageNameW` (`0` cost when unconfigured, zero DLL injection).

---

## 6. Known Risks & Next Steps (`Phase 3` — `M3`)

1. **Test Isolation (`RSK-06`)**: `DESKR_TEST_HEADLESS_DESKTOP=1` redirects cursor and personalization registry writes to temporary `HKCU\Software\deskr_test_*` subkeys and binds wallpaper management to a no-op handle during automated tests so user desktop state is never mutated.
2. **Next Milestone (`M3` — Core Widgets & Control Center Polish)**: Implement the single-process `WidgetHost` (`Feature` impl, `0` overhead when disabled, minute-aligned `TimeProvider` wakeups), the **4 v1.0 Core Widgets** (`Clock`, `Date/Calendar` with RFC 5545 `.ics` import, `Notes`, and `Pomodoro/Timer`), and Control Center settings search + 6-tab navigation rail (`Boxes`, `Wallpapers`, `Themes`, `Widgets`, `Cursors`, `Settings`).
