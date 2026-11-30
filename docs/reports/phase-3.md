# Phase 3 Completion Report (`deskr`)

- **Date**: 2026-11-30
- **Milestone**: Phase 3: Core Widgets, Curated Open-Source Asset Library & Modern Control Center UX (`M3`)
- **Target Tag**: `phase-3` (`v0.3.0`)
- **Specification**: `prompt.md` (§0–§15), `docs/PLAN.md` §3–§4 Phase 3 (`M3`)

---

## 1. Executive Summary & Environment

Phase 3 (`M3`) is complete with **zero new third-party Rust dependencies** (`Cargo.lock` runtime crate graph unchanged, `100%` `MIT OR Apache-2.0`). Alongside the single-process `WidgetHost` and the **4 v1.0 Core Widgets** (`Clock`, `Date/Calendar` with RFC 5545 `.ics` import, `Notes`, and `Pomodoro/Timer`), Phase 3 incorporates the full product-experience, desktop-icon safety, scrolling, external open-source asset library (`assets/`), and preview-before-apply Control Center (`--center`) UX upgrades while keeping `deskr.exe` at **`3.895 MB`** (`3,894,784 B`, well under the `12 MB` budget) and `widgets_4core` Private Working Set at **`15.565 MB`** (`<= 50.0 MB` budget).

### Local Host Environment

| Property | Value |
|---|---|
| Operating System | Windows 11 Pro 26H2 (Build `26300`) |
| Architecture | `x86_64` (`x86_64-pc-windows-msvc`) |
| Display / DPI | `1920x1080 @ 96 DPI` (100% single monitor) |
| GPU | NVIDIA GeForce RTX 3060 |
| Rust Toolchain | `rustc 1.100.0` (`edition = "2024"`) |
| Cargo Tools (Local) | `cargo-deny 0.22.0`, `cargo-cyclonedx 0.5.10`, `x86_64-unknown-linux-gnu` target |
| Third-Party Dependency Delta | `0` new external Rust crates added in Phase 3 |

---

## 2. What Shipped (`M3`)

| Area | Scope Delivered | Key Artifacts |
|---|---|---|
| **Box Behavior, Scrolling & Desktop Icon Safety** | Empty-by-default Boxes (`auto_route_desktop_to_inbox = false`, `hide_desktop_icons = false` defaults so `Inbox` is never auto-populated with Desktop icons), reliable manual OLE drag-and-drop (including hidden/system `.lnk`/`.url` shortcuts), dynamic unbounded scroll math (`compute_max_scroll_dip`) fixing the `2000 DIP` scroll ceiling, interactive scrollbar track/thumb scrubbing, keyboard scroll-into-view, framed empty-box drop zone, crisp 3-dot header action glyph, and `reconcile_desktop_icon_safety` ensuring native desktop icons never hide unless replacement Box surfaces are created, visible, and Direct2D-rendered cleanly | `crates/core/src/{config,layout_slots,layout}.rs`, `crates/ui-kit/src/{box_hit,box_scene_items,box_scene_backdrop}.rs`, `crates/features/src/{box_interaction,portal_inbox}.rs`, `crates/host/src/{lifecycle_handlers,event_loop_sync,icon_safety_tests}.rs`, `crates/app/src/{host_dnd_ops,host_input,host_render,host_surface}.rs` |
| **External Permissive Open-Source Asset Library (`assets/`)** | Curated external `assets/` directory kept separate from `deskr.exe`: `8` complete 17-role `MIT`-licensed cursor packs (`136` `.cur`/`.ani` files from `Posy's Improved Cursors` and `Capitaine Cursors` with per-pack `LICENSE` + `pack.toml`), `17` `CC0-1.0` wallpapers with Day/Night pairs, `6` curated library theme presets (`fluent_calm`, `slate_dark`, `paper_light`, `nordic_mist`, `desert_dusk`, `emerald_canopy`), full provenance in `assets/THIRD_PARTY_ASSETS.md` & `ASSETS.md`, `resolve_bundled_assets_dir`, and `OnceLock`-cached asset discovery | `assets/cursors/`, `assets/wallpapers/`, `assets/THIRD_PARTY_ASSETS.md`, `ASSETS.md`, `crates/core/src/paths.rs`, `crates/features/src/asset_library.rs` |
| **Single-Process Core Widget Host & 4 Core Widgets** | `WidgetHost` (`Feature` contract, `0` overhead when disabled, ref-counted minute-aligned/second-aligned `TimeProvider` wakeups), **Clock** (digital, analog skins, world-clock offset), **Date/Calendar** (memory-safe RFC 5545 `.ics` `VEVENT` parser with line unfolding and `TZID`/`Z` timestamp handling), **Notes** (inline focus/typing/persistence), **Pomodoro/Timer** (`toggle_run`, `reset`, `skip_phase`), desktop-layer widget surface rendering (`en` LTR + `ar` RTL), and parser fuzz targets | `crates/core/src/{widgets,widget_manifest,ics_parser}.rs`, `crates/features/src/widget_host.rs`, `crates/ui-kit/src/{widget_scene,widget_scene_clock,widget_scene_cards}.rs`, `crates/host/src/widget_sync.rs`, `crates/app/src/{host_widgets,host_widgets_ops}.rs`, `fuzz/fuzz_targets/fuzz_{ics,widget_manifest}.rs` |
| **Modern Windows 11 Control Center (`--center`) & Live Previews** | Section frames, geometric navigation rail (`Boxes`, `Wallpapers`, `Themes`, `Widgets`, `Cursors`, `Settings`), cross-tab instant settings search (`/`), proportional scrollbar, bounded 160-entry WIC/Win32 `CenterThumbCache` (`decode_wallpaper_thumbnail` + dual-pass alpha `decode_cursor_file_bitmap`), and preview-before-apply galleries across **Cursors** (`6`-role split Light/Dark preview stage + `Active` vs `Previewing` badge + one-click Windows default restore), **Wallpapers** (hero preview + Day/Night inset + `17+` gallery cards), **Themes** (miniature desktop composition preview + `9+` presets), and **Widgets** (4-widget catalog preview before adding) | `crates/platform-windows/src/preview_thumbs.rs`, `crates/app/src/{center_thumbs,center_runtime}.rs`, `crates/center/src/{ui_cards,ui_glyphs,views_cursors*,views_wallpapers*,views_themes*,views_widgets*,views_boxes*,views_settings,views_search}.rs`, `locales/{en,ar}.toml` |
| **Phase 3 Demo, E2E Suite & `widgets_4core` Perf Gate** | Compiled-binary `e2e_phase3_windows` integration test, extended `cargo xtask demo` + `scripts/demo-phase-3.ps1`, and `s6_spike --mode widgets-4core` integrated into `cargo xtask perf-gate` (`<= 50 MB` PWS budget) | `crates/app/tests/e2e_phase3_windows.rs`, `crates/app/examples/s6_spike/widgets_bench.rs`, `xtask/src/{demo,demo_ipc,perf_budget,perf_gate,perf_report}.rs`, `scripts/demo-phase-3.ps1` |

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
| `cargo check -p ... --target x86_64-unknown-linux-gnu --locked` | 9 portable crates (`core`, `anim`, `ui-kit`, `platform`, `platform-linux`, `ipc`, `features`, `center`, `worker`) | PASS (exit `0`) | Zero errors or warnings |
| `cargo test --workspace --locked` | Unit, `proptest`, `fuzz_parsers`, IPC/store/portal/guard/cursors/themes/widgets/WARP golden, compiled binary Phase 1, Phase 2 & Phase 3 E2E | PASS (exit `0`) | `100%` pass across all workspace test suites (`en` LTR + `ar` RTL + `200%` text scale + WCAG `>= 4.5:1` contrast) |
| `cargo bench --workspace --no-run --locked` | Workspace + `layout_bench`, `anim_bench`, `scene_bench` | PASS (exit `0`) | All 3 Criterion bench suites compiled cleanly |
| `scripts\demo-phase-3.ps1` (`cargo xtask demo`) | Isolated `portable.flag` `--host` + wizard + empty-box invariant + appearance + wallpaper/theme/cursor galleries + 4 Core Widgets (`Clock`, `DateCalendar`, `Notes`, `Pomodoro`) + `.ics` import + clean teardown | PASS (exit `0`) | Zero leftover processes or temp dirs; `%LOCALAPPDATA%\deskr\logs\deskr.log` unchanged at `59` lines |
| `cargo xtask perf-gate --ci` | Release `deskr.exe` size, isolated `--host` stub, headless `1000`-item anim + WARP D2D smoke | PASS (exit `0`) | `leftover_deskr_windows=0`, `leftover_temp_dirs=0` |
| `cargo xtask perf-gate` | Full live release `s6_spike` suite (`launch_probe`, `idle_3box`, `cycles_100`, `box_1000`, `widgets_4core`) on `WinSta0\Default` | PASS (exit `0`) | All §2/§7 budgets green; `leftover_deskr_windows=0`, `leftover_temp_dirs=0` |

---

## 4. Measured `perf-gate` Results vs §2 Budgets

All measurements below were collected directly from `cargo xtask perf-gate` and `cargo xtask perf-gate --ci` in the `--release` build with zero `EmptyWorkingSet` calls:

| §2 / §7 Budget Criterion | Target | Measured (`cargo xtask perf-gate`) | Measured (`perf-gate --ci`) | Status |
|---|---|---|---|---|
| Core executable size (stripped, external `assets/`) | `<= 12.000 MB` (`<= 11.444 MiB`) | `3,894,784 B` (`3.895 MB` / `3.714 MiB`) | `3,894,784 B` (`3.895 MB` / `3.714 MiB`) | PASS |
| Cold / Warm launch (`deskr --host` stub) | `<= 1000.0 ms` / `<= 500.0 ms` | `12.91 ms` cold / `11.49 ms` warm med | `12.13 ms` cold / `10.90 ms` warm med | PASS |
| First box visible (`launch_probe`, 3 DComp boxes) | `<= 1000.0 ms` / `<= 500.0 ms` | `200.40 ms` cold / `175.93 ms` warm med (`190.20 ms` max) | `SKIPPED (--ci)` | PASS |
| Idle CPU (`GetProcessTimes`, 5 s) | `0.0%` (`<= 0.05%`) | `0.0000%` | `SKIPPED (--ci)` | PASS |
| Idle wakeups (`MsgWait` / PDH steady & mean) | `<= 1.0 / s` | `0/5` (`0.000/s`) / `0.000/s` steady & mean (`pdh_ok=true`) | `SKIPPED (--ci)` | PASS |
| Idle GPU (`PDH \GPU Engine`) | `0%` (`<= 0.05%`) | `0.0000%` | `SKIPPED (--ci)` | PASS |
| Idle disk write ops (`GetProcessIoCounters`) | `0` ops | `0` ops | `SKIPPED (--ci)` | PASS |
| Private Working Set (`idle_3box`, boxes-only) | `<= 30.0 MB` | `22,478,848 B` (`22.479 MB` / `21.438 MiB`, `WS 72.941 MiB`, `Commit 67.367 MiB`) | `SKIPPED (--ci)` | PASS |
| 144 Hz Frame CPU (`idle_3box` mean / p95) | `p95 <= 2.0 ms` | `0.523 ms` mean / `0.988 ms` p95 (`7.005 ms` max, `draw_ok=true`) | `SKIPPED (--ci)` | PASS |
| 100 surface open/close cycles | Bounded PWS (`<= 2.0 MiB` delta), `0` leaks | `13.895 -> 14.172 MiB` (`+0.277 MiB`), `2.75 ms` mean, `3.31 ms` p95, `0` leaks | `SKIPPED (--ci)` | PASS |
| 1,000-item box + `IconCache` (`512` CPU / `256` GPU) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB`, `20/20` tiles | `0.593 ms` mean / `1.043 ms` p95 (`8.867 ms` max), `512` entries (`4,145,152 B`), `143` evictions, `20/20` tiles (`0` blank), `PWS 28,446,720 B` (`28.447 MB` / `27.129 MiB`) | `ci_micro`: `0.015 ms` mean / `0.025 ms` p95, `warp_smoke_ok=true`, `PWS 9,691,136 B` (`9.691 MB`) | PASS |
| **3 Boxes + 4 Core Widgets (`widgets_4core`)** | **`p95 <= 2.0 ms`, `PWS <= 50.0 MB`, `idle_cpu <= 0.05%`, `0` disk ops** | **`0.442 ms` mean / `0.783 ms` p95 (`3.406 ms` max), `PWS 15,564,800 B` (`15.565 MB` / `14.844 MiB`), `idle_cpu 0.0260%`, `0` disk ops, `draw_ok=true`** | `SKIPPED (--ci)` | **PASS** |
| Cleanup (`leftover_deskr_windows` / `leftover_temp_dirs`) | `0` / `0` | `0` / `0` | `0` / `0` | PASS |

---

## 5. Next Steps (`Phase 4` — `M4` / `v1.0`)

1. **Accessibility & Win32 UI Automation**: Expose `IRawElementProviderSimple` (`WM_GETOBJECT`) names and roles across `DesktopLayerWindow` (Boxes & Core Widgets) and `CenterWindow` (`--center`) in English and Arabic.
2. **Expanded WARP Golden Suite & Criterion Benchmarks**: Extend Direct2D WARP offscreen golden tests across Boxes, all 4 Core Widgets, and Control Center galleries (`Light`, `Dark`, `High Contrast`, `en` LTR, `ar` RTL, `100% / 125% / 150% / 200%` DPI) and capture release Criterion benchmark metrics.
3. **Linux Feasibility ADR, Governance & QA Docs**: Deliver `ADR-0012` (Linux Wayland `zwlr_layer_shell_v1` / GNOME limitation), `docs/QA.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/` templates, `docs/GOOD_FIRST_ISSUES.md`, and comprehensive `README.md`.
4. **Opt-In Signed Update Check, `assets/` Packaging & `v1.0` Release**: Add opt-in `WinHTTP` + Windows CNG ECDSA P-256 / SHA-256 GitHub Releases update verification (`0` network by default), bundle `assets/` alongside `deskr.exe` in `portable.zip` and the per-user installer, generate `packaging/winget/` manifests, run the 10-minute `cargo xtask perf-gate --soak` gate, and tag `phase-4` / `v1.0`.
