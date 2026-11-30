# Phase 4 (`v1.0.0`) Completion Report (`deskr`)

- **Date**: 2026-11-30
- **Milestone**: Phase 4: Hardening, Win32 UI Automation, Multi-DPI WARP Goldens, Opt-In Signed Updates, Packaging & `v1.0.0` Release (`M4`)
- **Target Tags**: `phase-4`, `v1.0` (`v1.0.0`)
- **Specification**: `prompt.md` (§0–§15), `docs/PLAN.md` §3–§4 Phase 4 (`M4`)

---

## 1. Executive Summary & Environment

Phase 4 (`M4` / `v1.0.0`) is complete with **zero new third-party Rust dependencies** (`Cargo.lock` runtime crate graph unchanged across Phases 2, 3, and 4; `100%` `MIT OR Apache-2.0`). By using native Windows OS components (`uiautomationcore.dll` for `IRawElementProviderSimple`, `winhttp.dll` for opt-in TLS 1.2/1.3 GitHub manifest checks, and `bcrypt.dll` Windows CNG for NIST P-256 ECDSA signature verification), the stripped `deskr.exe` binary remains **`3.936 MB`** (`3,935,744 B`, well under the `12 MB` budget) and passed the full **10-minute (`600s`) `cargo xtask perf-gate --soak`** gate (`0/600` idle wakeups, `0.0024%` idle CPU, `0.0000%` idle GPU, `0` disk writes, `22.254 MB` boxes-only PWS, `15.557 MB` `widgets_4core` PWS).

### Local Host Environment

| Property | Value |
|---|---|
| Operating System | Windows 11 Pro 26H2 (Build `26300`) |
| Architecture | `x86_64` (`x86_64-pc-windows-msvc`) |
| Display / DPI | `1920x1080 @ 96 DPI` (100% single monitor) |
| GPU | NVIDIA GeForce RTX 3060 |
| Rust Toolchain | `rustc 1.100.0` (`edition = "2024"`) |
| Cargo Tools (Local) | `cargo-deny 0.22.0`, `cargo-cyclonedx 0.5.10`, `x86_64-unknown-linux-gnu` target |
| Third-Party Dependency Delta | `0` new external Rust crates added in Phase 4 |

---

## 2. What Shipped (`M4` / `v1.0.0`)

| Area | Scope Delivered | Key Artifacts |
|---|---|---|
| **Accessibility, Win32 UIA & Keyboard Polish** | Server-side COM `IRawElementProviderSimple` (`WM_GETOBJECT` / `UiaRootObjectId`) across `DesktopLayerWindow` (`DesktopBox` -> `UIA_GroupControlTypeId` `50026`, `DesktopWidget` -> `UIA_PaneControlTypeId` `50033`) and `CenterWindow` (`ControlCenter` -> `UIA_WindowControlTypeId` `50032`) with live English and Arabic localized names/roles, plus Control Center keyboard focus auto-scroll-into-view and `PageUp`/`PageDown`/`Home`/`End` navigation | `crates/platform/src/lib.rs`, `crates/platform-windows/src/{uia_provider,desktop_window,desktop_window_state,center_window}.rs`, `crates/center/src/keyboard.rs`, `crates/app/src/{host_adapter,host_widgets}.rs` |
| **Expanded Multi-DPI WARP Goldens & Benchmarks** | Reusable `D2dRenderer::render_scene_offscreen_bgra`, Direct2D WARP offscreen golden pixel readback across empty drop-zone Boxes, populated Boxes, all 4 Core Widgets (including analog Clock & `.ics` agenda), and all 6 Control Center tabs + First-Run Wizard in Light, Dark, High Contrast, `en` LTR, `ar` RTL, and `96 / 120 / 144 / 192` DPI (`100% / 125% / 150% / 200%`), exported golden UI screenshots + animated GIF, and Criterion microbenchmarks | `crates/render-d2d/src/{offscreen,golden_m4_tests}.rs`, `crates/app/tests/m4_a11y_and_golden_windows.rs`, `docs/screenshots/{deskr_overview.gif,center_cursors_preview.png,center_themes_ar_rtl.png,center_widgets_light.png}` |
| **Opt-In Signed GitHub Update Checker** | `general.check_for_updates` (`false` by default — zero network calls when `false`), pure-Rust FIPS 180-4 SHA-256 + `UpdateManifest` (`https://github.com/` enforcement, SemVer comparison, `fuzz_update_manifest`), `WinHTTP` TLS 1.2/1.3 HTTPS transport (`5s` timeout, bounded `<= 64 KiB` read), Windows CNG (`BCryptVerifySignature`) NIST P-256 ECDSA signature verification, and localized `Settings` controls (`en` + `ar` RTL) | `crates/core/src/{sha256,update_manifest,config}.rs`, `crates/platform/src/updater.rs`, `crates/platform-windows/src/{update_cng,update_winhttp}.rs`, `fuzz/fuzz_targets/fuzz_update_manifest.rs`, `crates/center/src/views_settings.rs` |
| **Docs, Linux Wayland ADR & OSS Governance** | `ADR-0012` (Wayland `zwlr_layer_shell_v1` on `wlroots`/KDE vs GNOME `Mutter` limitation), `docs/QA.md` manual & automated matrix, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md` (threat model + SignPath Authenticode signing guide), `.github/` issue & PR templates, `docs/GOOD_FIRST_ISSUES.md`, and updated `README.md` / `DESIGN.md` / `ARCHITECTURE.md` | `docs/adr/0012-linux-wayland-desktop-layer-feasibility.md`, `docs/QA.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/ISSUE_TEMPLATE/`, `.github/PULL_REQUEST_TEMPLATE.md`, `docs/GOOD_FIRST_ISSUES.md`, `README.md` |
| **`v1.0.0` Packaging, `assets/` Bundling & `winget`** | Workspace version bump to `1.0.0`, external `assets/` (`8` `MIT` cursor packs + `17` `CC0-1.0` wallpapers + `THIRD_PARTY_ASSETS.md`) bundled alongside `deskr.exe` in `portable.zip` and per-user installers (`WiX`, `NSIS`, and native `IExpress`), smoke-tested clean install/uninstall OS restoration, CycloneDX SBOM, `SHA256SUMS.txt`, and `packaging/winget/` v1.6.0 manifests | `Cargo.toml`, `xtask/src/{package,package_installer}.rs`, `packaging/{wix/deskr.wxs,nsis/deskr.nsi,winget/}` |

---

## 3. Criterion Microbenchmark Results (`--release`)

| Suite (`cargo bench`) | Benchmark | Measured Median (`[low .. high]`) |
|---|---|---|
| `deskr-core` (`layout_bench`) | `snap_box_rect_12_peers` | `44.739 ns` (`[44.672 ns .. 45.007 ns]`) |
| `deskr-core` (`layout_bench`) | `compute_item_slots_1000` | `2.0927 us` (`[2.0905 us .. 2.1017 us]`) |
| `deskr-core` (`layout_bench`) | `snapshot_restore_1000_items` | `737.60 us` (`[735.97 us .. 738.00 us]`) |
| `deskr-anim` (`anim_bench`) | `spring_step_clamped_144hz` | `6.5640 ns` (`[6.5326 ns .. 6.6894 ns]`) |
| `deskr-anim` (`anim_bench`) | `tween_step_144hz` | `4.0650 ns` (`[4.0399 ns .. 4.0713 ns]`) |
| `deskr-ui-kit` (`scene_bench`) | `build_box_scene_1000_rtl` | `4.7882 us` (`[4.7561 us .. 4.9167 us]`) |

---

## 4. `v1.0.0` Release Artifacts (`cargo xtask package`)

| Artifact | Size | SHA-256 | Smoke Verification |
|---|---|---|---|
| `deskr-1.0.0-windows-x64-portable.zip` | `10,332,206 B` (`10.332 MB`) | `d11ecc7f80859f8b7d4a602ea0fc935a525838dabae510b722d293c6d44b1273` | Unpacked in temp scratch; `portable.flag` isolated `./data/`, `assets/THIRD_PARTY_ASSETS.md` & `assets/cursors/` verified |
| `deskr-1.0.0-windows-x64-setup.exe` | `9,887,744 B` (`9.888 MB`) | `4a647352f51be7a6a8cf44eacd4af6029e698f7c8e926a581019531b5e1453de` | Non-admin `/Q` install -> verified `deskr.exe`, `locales/ar.toml`, `assets/` -> `uninstall.cmd` (`--restore-defaults`) removed `100%` of files & `HKCU` keys |
| `deskr-1.0.0-sbom.cdx.json` | `60,128 B` (`60.1 KB`) | `b5056288441935bf6b8a6f36290c113558adc346197a61ab7eb59da49107d5f7` | CycloneDX `1.5` JSON SBOM |

---

## 5. Measured 10-Minute `--soak` `perf-gate` Results vs §2 Budgets

All measurements below were collected from `cargo xtask perf-gate --soak` (`600s` live idle soak on `WinSta0\Default`) and `cargo xtask perf-gate --ci` in `--release` mode with zero `EmptyWorkingSet` calls:

| §2 / §7 Budget Criterion | Target | Measured (`perf-gate --soak`, `600s`) | Measured (`perf-gate --ci`) | Status |
|---|---|---|---|---|
| Core executable size (stripped, external `assets/`) | `<= 12.000 MB` (`<= 11.444 MiB`) | `3,935,744 B` (`3.936 MB` / `3.753 MiB`) | `3,936,768 B` (`3.937 MB` / `3.754 MiB`) | PASS |
| Cold / Warm launch (`deskr --host` stub) | `<= 1000.0 ms` / `<= 500.0 ms` | `15.76 ms` cold / `12.76 ms` warm med | `14.13 ms` cold / `12.71 ms` warm med | PASS |
| First box visible (`launch_probe`, 3 DComp boxes) | `<= 1000.0 ms` / `<= 500.0 ms` | `227.98 ms` cold / `191.41 ms` warm med (`197.37 ms` max) | `SKIPPED (--ci)` | PASS |
| **10-Minute Idle CPU (`GetProcessTimes`, `600 s`)** | **`0.0%` (`<= 0.05%`)** | **`0.0024%`** | `SKIPPED (--ci)` | **PASS** |
| **10-Minute Idle Wakeups (`MsgWait` / PDH)** | **`<= 1.0 / s`** | **`0/600` (`0.000/s`) / `0.000/s` mean & steady (`pdh_ok=true`)** | `SKIPPED (--ci)` | **PASS** |
| **10-Minute Idle GPU (`PDH \GPU Engine`, `599` samples)** | **`0%` (`<= 0.05%`)** | **`0.0000%`** | `SKIPPED (--ci)` | **PASS** |
| **10-Minute Idle Disk Writes (`GetProcessIoCounters`)** | **`0` ops** | **`0` ops** | `SKIPPED (--ci)` | **PASS** |
| Private Working Set (`idle_3box`, boxes-only after `600 s`) | `<= 30.0 MB` | `22,253,568 B` (`22.254 MB` / `21.223 MiB`, `WS 74.125 MiB`, `Commit 67.262 MiB`) | `SKIPPED (--ci)` | PASS |
| 144 Hz Frame CPU (`idle_3box` mean / p95) | `p95 <= 2.0 ms` | `0.553 ms` mean / `1.083 ms` p95 (`7.541 ms` max, `draw_ok=true`) | `SKIPPED (--ci)` | PASS |
| 100 surface open/close cycles | Bounded PWS (`<= 2.0 MiB` delta), `0` leaks | `13.984 -> 14.168 MiB` (`+0.184 MiB`), `3.02 ms` mean, `3.75 ms` p95, `0` leaks | `SKIPPED (--ci)` | PASS |
| 1,000-item box + `IconCache` (`512` CPU / `256` GPU) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB`, `20/20` tiles | `0.519 ms` mean / `0.771 ms` p95 (`8.479 ms` max), `512` entries (`4,145,152 B`), `143` evictions, `20/20` tiles (`0` blank), `PWS 28,528,640 B` (`28.529 MB` / `27.207 MiB`) | `ci_micro`: `0.019 ms` mean / `0.026 ms` p95, `warp_smoke_ok=true`, `PWS 9,646,080 B` (`9.646 MB`) | PASS |
| 3 Boxes + 4 Core Widgets (`widgets_4core`) | `p95 <= 2.0 ms`, `PWS <= 50.0 MB`, `idle_cpu <= 0.05%`, `0` disk ops | `0.443 ms` mean / `0.803 ms` p95 (`3.105 ms` max), `PWS 15,556,608 B` (`15.557 MB` / `14.836 MiB`), `idle_cpu 0.0000%`, `0` disk ops, `draw_ok=true` | `SKIPPED (--ci)` | PASS |
| Cleanup (`leftover_deskr_windows` / `leftover_temp_dirs`) | `0` / `0` | `0` / `0` | `0` / `0` | PASS |

---

## 6. `M-Final`: Reconciled v1.0 Opaque-Box E2E & Adversarial Verification

`tests/e2e/` (`7` standalone Cargo crates, `#![forbid(unsafe_code)]`, `MIT OR Apache-2.0` enforced via `tests/e2e/deny.toml`, `<= 400` lines per `.rs` file, zero product-crate imports) was reconciled to the approved 15-feature v1.0 scope (`F1`–`F14` + `F19`) and executed live against `deskr.exe` (`--phase all --strict`):

| Tier | Scope | Registered | Passed | Skipped | Failed | Status |
|---|---|---|---|---|---|---|
| **Tier 1 (`Tier1Feature`)** | Happy-path opaque-box tests (`6` per active feature) | `90` | `90` | `0` | `0` | **PASS** |
| **Tier 2 (`Tier2Boundary`)** | Boundary, invalid input, error & recovery tests (`6` per active feature) | `90` | `90` | `0` | `0` | **PASS** |
| **Tier 3 (`Tier3Pairwise`)** | Cross-feature pairwise integration (`T3-01`..`T3-15`) | `15` | `15` | `0` | `0` | **PASS** |
| **Tier 4 (`Tier4Workload`)** | End-to-end real-world user journeys (`T4-01`..`T4-08`) | `8` | `8` | `0` | `0` | **PASS** |
| **Tier 5 (`Tier5Adversarial`)** | Oversized/truncated/unauthenticated IPC, zip-slip/bomb, `.ani`/SVG/`.ics` fuzzing, double-corrupt `redb`+journal, 3-in-5m Safe Mode, surface-verified icon safety, and repo compliance (`T5-01`..`T5-10`) | `10` | `10` | `0` | `0` | **PASS** |
| **Total (`--phase all --strict`)** | **All 15 v1.0 Features (`F1`–`F14`, `F19`)** | **`213`** | **`213`** | **`0`** | **`0`** | **PASS** |

Host hygiene post-run: `0` residual `deskr.exe` processes, `0` leaked `%TEMP%` sandboxes, and `%LOCALAPPDATA%\deskr\logs\deskr.log` untouched (`59` lines).
