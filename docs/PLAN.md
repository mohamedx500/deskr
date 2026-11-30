# deskr Project Plan

Version: 2.0 (Revised v1.0 Scope — Approved `2026-11-26`)
Authoritative Specification: `prompt.md` (§0–§15), Owner Requirements (`R1–R7`), and User-Approved v1.0 Scope Revision (`2026-11-26`)

## 1. Product Identity, Architecture, and Engineering Governance

- **Product Name**: `deskr` (centralized in `crates/core/src/brand.rs` and `[workspace.metadata.deskr]`).
- **License**: `MIT OR Apache-2.0`, enforced via `deny.toml` and `cargo-deny`.
- **Localization**: English (`en`) default; Arabic (`ar`) first non-English translation with full RTL layout mirroring (`R6`).
- **Process Model**: Single binary (`deskr.exe`) with four execution modes:
  - `--host`: Resident desktop host (desktop boxes, 4 core widgets, wallpaper engine via documented Windows `IDesktopWallpaper`, tray icon, hotkeys, built-in feature modules, per-user named-pipe IPC server). Event-driven only; zero polling loops; zero `timeBeginPeriod`; zero WebView/Electron.
  - `--center`: Control Center UI launched on demand and exiting on close so memory returns to the OS.
  - `--guard`: Minimal watchdog waiting on `--host` process handle (zero CPU) to restore journaled OS state if `--host` terminates unexpectedly.
  - `--worker`: Short-lived runner for heavy one-off jobs in v1.0 (SVG-to-cursor rasterization, cached wallpaper pre-blur for box frosted glass), exiting immediately on completion.
  - Additional CLI command: `--restore-defaults`.
- **Layering & Safety Rules**:
  - `app` -> `{host, center, guard, worker}` -> `features` -> `{core, anim, ui-kit, platform, ipc}`; `platform-windows` and `render-*` implement `platform` / `ui-kit` traits (`15` workspace crates: `14` under `crates/` plus `xtask`, with `fuzz/` excluded).
  - `#![forbid(unsafe_code)]` in every crate except `platform-windows` and `render-*`. Every `unsafe` block requires a `// SAFETY:` comment behind a safe wrapper API.
  - Zero Win32/COM/WinRT dependencies or imports outside `platform-windows` and `render-*`.
  - `SetWinEventHook` (if used) is restricted strictly to `WINEVENT_OUTOFCONTEXT`; the in-context flag is prohibited everywhere in the repository (`R4`), with zero DLL injection or hooking into `explorer.exe` or other processes.
  - Code limits: <= 400 lines per `.rs` file, <= 60 lines per function, `thiserror` in libraries, `anyhow` only in binaries (`crates/app`, `xtask`), zero `unwrap()`/`expect()` outside tests, zero emojis anywhere, original code and permissively licensed assets only.
- **Release Budgets (`prompt.md` §2 — Unchanged)**:
  - Idle CPU: `0.0%`, <= 1 wakeup/s average.
  - Private working set: <= 30 MB boxes-only, <= 50 MB with core widgets on, <= 80 MB hard ceiling.
  - Idle GPU: `0%`; animations hold display refresh rate (60–240 Hz) with <= 2 ms CPU per frame.
  - Disk: no idle writes except debounced atomic state saves (<= 1 per 10 s).
  - Network: none unless the user enables the opt-in signed GitHub update check; zero telemetry.
  - Launch latency: first box visible <= 500 ms warm / <= 1 s cold.
  - Core executable size: <= 12 MB stripped.

## 2. Spike Schedule and Gate Matrix

| Spike | Timing | Scope | ADR Artifact | Status / Gate Condition |
|---|---|---|---|---|
| **S1** (+ R3) | Phase 0 (M0.2) | Desktop-layer per-pixel-alpha window (`Win+D`, Task View, Explorer restart `TaskbarCreated`, mixed DPI, Win10/11 child-`WorkerW` runtime detection, `WINEVENT_OUTOFCONTEXT` only, `WinSta0\Default` boundary), plus 5-scenario R3 desktop icon restoration verification | `docs/adr/0001-s1-desktop-layer-and-icon-restoration.md` | **DONE** (`phase-0`); desktop-icon hiding enabled (`ADR-0001`, `ADR-0008`) |
| **S2** | Phase 0 (M0.3) | Renderer comparison: (A) Direct2D/DirectWrite + DirectComposition (`windows-rs`), (B) CPU `tiny-skia` + layered windows, (C) Slint software renderer on idle memory, 144 Hz frame smoothness (<= 2 ms CPU/frame), per-pixel alpha, text + Arabic RTL, Linux portability | `docs/adr/0002-s2-renderer-selection.md` | **DONE** (`phase-0`); D2D/DWrite/DComp selected |
| **S3** | Phase 0 (M0.4) | Icon pipeline (`IShellItemImageFactory` + bounded LRU cache + DPI scaling) and OLE drag-and-drop with Explorer | `docs/adr/0003-s3-icon-pipeline-and-ole-dnd.md` | **DONE** (`phase-0`) |
| **S6** | Phase 0 (M0.5) | Honest release-build `cargo xtask perf-gate` harness measuring PWS, commit, CPU%, wakeups/s, and GPU utilization | `docs/adr/0004-s6-perf-gate-harness.md` | **DONE** (`phase-0`) |
| **S4** | Pre-Phase 2 (`M2-S4-Doc`) | Wallpaper host window (`OwnedPopup` vs `ChildBehindDefView`) + depth-matte compositing empirical research on Win11 26H2 | `docs/adr/0009-s4-wallpaper-host-research.md` | **RESEARCH PRESERVED** (`ADR-0009`); custom `WallpaperHostWindow` / video / depth-matte deferred post-v1.0; v1.0 uses OS `IDesktopWallpaper` |
| **S5** | Post-v1.0 | Extension script runtime selection (`mlua` vs `Rhai` vs `wasmi`) | Deferred post-v1.0 | Deferred until extension development is scheduled post-v1.0 |

## 3. v1.0 Release Scope Matrix

| Area | In-Scope for v1.0 | Deferred Post-v1.0 (Zero Active Scaffolding in v1.0) |
|---|---|---|
| **Desktop Boxes** | Box -> Tabs -> Items (FileId + path fallback), rename tracking, missing-item cleanup, Manual / Folder Portal / Rule-based tabs, all 9 sort modes, in-box instant filter, snap/Freeze/per-monitor layouts, named & auto snapshots, OLE D&D, `IContextMenu` + deskr menu, drop-to-open-with, `anim` springs, double-click toggle, hotkeys, cursor-away fade, `--guard` + Safe Mode + `--restore-defaults` | Private Boxes (Windows Hello / vault encryption), Smart Tabs (`recent`, `most_used`), Global Search & Launcher (`§5.8`) |
| **Box Appearance & Themes** | Per-box color, active/away opacity, title font & visibility modes, cached pre-blurred wallpaper crop frosted glass (`--worker`), `.deskrtheme` zip bundle + one-click apply/revert, user-mode taskbar & desktop icon tweaks | Custom OS shell patching or Windhawk-style binary mods |
| **Wallpapers** | Local static per-monitor (fit modes), local slideshow (interval/TOD/login), day/night sets via Windows `IDesktopWallpaper` (0 resident RAM/GPU), local folders & D&D import, mandatory auto-pause rules + transactional snapshot/restore | Video wallpapers, shader/procedural wallpapers, `WallpaperHostWindow` custom cross-fades, online wallpaper providers (Unsplash/Pexels/NASA APOD), subject segmentation / depth matte |
| **Cursors** | All Windows cursor roles, `.cur`/`.ani` and SVG (`--worker` rasterized per DPI), live preview, per-role override, size scaling, export/share, transactional snapshot & restore (`exit`/`--guard`/`--restore-defaults`), opt-in click-ripple / spotlight | N/A (retained in v1.0) |
| **Widgets** | Single-process widget host (manifest + layout + data-binding, ref-counted shared providers) + **strictly 4 core widgets**: **Clock** (digital/analog skins/world clocks), **Date/Calendar** (`.ics` import), **Notes**, **Pomodoro/Timer** | Depth-Effect Clock, Weather (Open-Meteo), System Monitor, Media Controller, Picture Frame, Quick Links |
| **Island & Extensions** | None in v1.0 (`crates/plugin-api`, `crates/plugin-host`, `ext` CLI, `island_morph` removed from active workspace) | Entire Island & Live Activity API (old Phase 4), Extension runtime/SDK/gallery & Spike S5 (old Phase 5) |
| **Control Center, A11y, i18n, Packaging** | `--center` Control Center (<= 3-step first-run wizard, live previews, settings search), English + Arabic RTL mirroring, AccessKit/UIA, >= 4.5:1 contrast, OS motion/transparency/HC/text-scale respect, golden tests, fuzzing, `winget`, non-admin per-user installer, `portable.zip`, checksums, SBOM, opt-in signed GitHub update check, clean uninstall restore | Linux/macOS runtime builds (Linux Wayland feasibility ADR only in v1.0) |

## 4. Revised Roadmap & Phase Acceptance Criteria (`M0` -> `M-Final`)

### `M0`: Phase 0 — Foundation, Scaffold, and Core Spikes (**DONE**, `85d3eeb`, tag `phase-0`)
- Workspace, `xtask` (`run`, `perf-gate`, `lint-deps`), CI, `deny.toml`, Spikes **S1 + R3** (`ADR-0001`), **S2** (`ADR-0002`), **S3** (`ADR-0003`), **S6** (`ADR-0004`), and `docs/reports/phase-0.md`.

### `M1`: Phase 1 — Boxes MVP (**DONE**, `35d16a5`, tag `phase-1`)
- Embedded `redb` store (`ADR-0005`), SID-ACL IPC (`ADR-0006`), 256-entry GPU icon budget (`ADR-0007`), zero-injection `UnboxedDesktopOverlay` (`ADR-0008`), `Box -> Tabs -> Items`, Manual/Portal/Rule tabs, 9 sorts, instant filter, OLE D&D, `IContextMenu`, `--guard`, Safe Mode, tray icon, `--center` skeleton + <= 3-step wizard, Phase 1 demo, packaging, and `docs/reports/phase-1.md`.

### `M2-S4-Doc`: S4 Research Preservation & Approved Scope Cleanup (**DONE**, `98bd73c`)
- Preserve all measured S4 empirical findings in `docs/adr/0009-s4-wallpaper-host-research.md`.
- Revert uncommitted S4 prototype code (`wallpaper_host*.rs`, `depth_matte.rs`, `image_codec.rs`, `wic_codec*.rs`, `prepare-matte`, `s4_spike/`) so no unused code remains speculatively (WIC decode/encode will be wired directly in `M2` when pre-blur and theme previews consume it).
- Remove deferred extension and Island scaffolding (`crates/plugin-api`, `crates/plugin-host`, `ext` CLI, `EXT_EXTENSION`, `PluginHost::default()`, `SpringProfiles::island_morph`) while retaining the internal `Feature` lifecycle trait and `crates/worker/` (`--worker` for SVG-to-cursor and wallpaper pre-blur).
- Update `docs/PLAN.md`, `CHANGELOG.md`, docs, crate `README.md`s, and CI (`15` workspace crates) and pass all fmt/clippy/lint-deps/doc/deny/Linux/test/`perf-gate` checks.

### `M2`: Phase 2 — Look and Feel (Box Appearance, Local Wallpapers, Cursors, Themes) (**DONE**, tag `phase-2`)
- **Deliverables**:
  - Box appearance: per-box color, active and cursor-away opacity, title font, title visibility modes (`always`, `mouseover`, `never`, tab mode), cached pre-blurred wallpaper crop frosted glass via `--worker` (with WIC decode/encode wired directly for pre-blur & theme previews).
  - Local wallpapers: static per monitor (fit modes), local slideshow (interval, time of day, login), day/night sets using documented Windows `IDesktopWallpaper` COM API (0 resident RAM/GPU), local folders & D&D import, mandatory auto-pause rules, transactional snapshot/restore.
  - Cursors: all Windows cursor roles, `.cur`/`.ani` and SVG rasterized per DPI via `--worker`, live preview, per-role override, size scaling, export/share, transactional snapshot & multi-path restore (`exit`/`--guard`/`--restore-defaults`), opt-in click-ripple/spotlight.
  - Themes & personalization: `.deskrtheme` zip bundle + one-click apply/revert, user-mode taskbar & desktop icon tweaks, interoperability ADR (`ADR-0010`) for external tweaking tools.
- **Acceptance Gate**: Image/cursor/theme parser fuzz targets + unit/proptest/golden tests pass; Phase 2 demo passes; `perf-gate` green (`<= 30 MB` boxes-only, `0.0%` idle CPU/GPU, `<= 1` wakeup/s, `<= 2 ms` frame p95); `CHANGELOG.md` + `docs/reports/phase-2.md` updated; tagged build `phase-2`.

### `M3`: Phase 3 — Core Widgets, Open-Source Asset Library & Modern Control Center UX (**DONE**, tag `phase-3`)
- **Deliverables**:
  - **Box Behavior, Scrolling & Desktop Icon Safety**: Newly created Boxes start empty (`auto_route_desktop_to_inbox = false`; never auto-populate `Inbox` with Desktop icons), reliable manual drag-and-drop (including hidden/system `.lnk`/`.url` shortcuts), unbounded dynamic scroll math (`compute_max_scroll_dip`) + interactive scrollbar track/thumb scrubbing + keyboard scroll-into-view, and `reconcile_desktop_icon_safety` ensuring native desktop icons never hide unless replacement Box surfaces are displayed and Direct2D-rendered cleanly.
  - **Curated Permissive Open-Source Asset Library (`assets/`)**: External `assets/cursors/` (`8` complete `MIT`-licensed 17-role `.cur`/`.ani` packs) and `assets/wallpapers/` (`17` `CC0-1.0` wallpapers with Day/Night pairs) + `6` curated library themes (`assets/THIRD_PARTY_ASSETS.md`), kept separate from `deskr.exe` (`~3.5 MB`).
  - **Single-Process Core Widget Host**: Manifest + declarative layout + data bindings, ref-counted demand/event-driven shared providers (`0` overhead when disabled), hosting strictly **4 core widgets**: **Clock** (digital, analog skins, world clocks; minute-boundary redraw unless seconds shown), **Date/Calendar** (`.ics` agenda import), **Notes**, **Pomodoro/Timer**.
  - **Modern Windows 11 Control Center (`--center`) & Preview-Before-Apply Galleries**: Section frames, geometric navigation rail (`Boxes`, `Wallpapers`, `Themes`, `Widgets`, `Cursors`, `Settings`), instant cross-section search (`/`), scrollbar, and live WIC/Win32 thumbnail preview-before-apply stages across Cursors (`6`-role split Light/Dark preview + Windows default restore), Wallpapers, Themes (miniature desktop composition), and Widgets.
- **Acceptance Gate**: Widget manifest & `.ics` parser fuzz/unit tests pass; Phase 3 demo passes; `perf-gate` green (`<= 50 MB` PWS with core widgets on, `0.0%` idle CPU/GPU, `<= 1` wakeup/s); `CHANGELOG.md` + `docs/reports/phase-3.md` updated; tagged build `phase-3`.

### `M4`: Phase 4 — Hardening, Accessibility, Arabic RTL, Docs, Packaging & v1.0 RC (**DONE**, tag `phase-4` / `v1.0`)
- **Deliverables**:
  - Accessibility & i18n (`R6`): full keyboard nav + auto-scroll-into-view, Win32 UI Automation (`IRawElementProviderSimple` on `WM_GETOBJECT`) names & roles, >= 4.5:1 contrast, OS reduce-motion/transparency/high-contrast/text-scale respect, English + Arabic RTL mirroring across boxes, 4 core widgets, and Control Center.
  - Test completeness: unit tests, `proptest` invariants, IPC/persistence integration tests, `9` parser fuzz targets (`fuzz_config`, `fuzz_motion`, `fuzz_preblur`, `fuzz_cursor`, `fuzz_svg_cursor`, `fuzz_theme`, `fuzz_ics`, `fuzz_widget_manifest`, `fuzz_update_manifest`), `criterion` benchmarks, WARP golden-image tests (Light, Dark, High Contrast, RTL Arabic, `100/125/150/200%` DPI across Boxes, 4 Core Widgets, and Control Center).
  - Docs & OSS readiness: `docs/DESIGN.md`, `docs/ARCHITECTURE.md`, `docs/QA.md`, `ADR-0012` (Linux Wayland `zwlr-layer-shell-v1`/GNOME feasibility), `README.md` with rendered GIF/PNG previews, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `.github/` issue/PR templates, `docs/GOOD_FIRST_ISSUES.md`.
  - Packaging & release: `portable.zip` (`portable.flag` + external `assets/`), non-admin per-user installer (`packaging/wix/deskr.wxs`, `packaging/nsis/deskr.nsi`, IExpress setup EXE bundling `assets/`), `packaging/winget/` manifests, SHA256 checksums, CycloneDX SBOM, opt-in `WinHTTP` + Windows CNG ECDSA P-256 signed GitHub Releases update check (`0` network by default), clean uninstall OS restoration.
- **Acceptance Gate**: All §2/§9/§10 gates green including 10-minute `--soak` `perf-gate`; `docs/reports/phase-4.md`; tagged `phase-4` / `v1.0`.

### `M-Final`: Reconciled v1.0 E2E Suite & Adversarial Hardening (**DONE**, tag `v1.0`)
- Reconciled the standalone opaque-box E2E workspace (`tests/e2e/`, `7` crates, `#![forbid(unsafe_code)]`, `MIT OR Apache-2.0`, excluded from root workspace via `[workspace].exclude = ["fuzz", "tests/e2e"]`) to the approved 15-feature v1.0 scope (`F1`–`F14` + `F19`), removing deferred post-v1.0 suites and fixtures (`F15` Depth Clock, `F16` Island, `F17` Extensions, `F18` Global Search, Private Boxes, Smart Tabs, video wallpapers, deferred widgets).
- Added opt-in headless test-isolation hooks (`DESKR_TEST_HEADLESS_DESKTOP=1`, `DESKR_PUBLIC_DESKTOP_DIR`) so live `--host`, `--guard`, and `--restore-defaults` E2E runs never mutate user wallpapers, cursors, taskbar settings, or `%LOCALAPPDATA%\deskr`.
- Passed `100%` of the reconciled 5-tier suite (`213/213` passed, `0` skipped, `0` failed under `deskr-e2e-runner --phase all --strict`: `90` Tier 1 + `90` Tier 2 + `15` Tier 3 pairwise + `8` Tier 4 real-world workloads + `10` Tier 5 adversarial IPC/parser/crash/safety tests), regenerated `v1.0.0` `dist/` release artifacts, and tagged `v1.0`.

## 5. Risk Register

| ID | Risk | Impact | Likelihood | Mitigation |
|---|---|---|---|---|
| RSK-01 | OneDrive sync locks on `target/` causing `link.exe` LNK1104 / PDB lock errors and quota bloat | High | High | Keep `CARGO_TARGET_DIR` outside OneDrive (e.g. `%USERPROFILE%\.cache\deskr-target`) in dev scripts and `README.md` without hardcoding machine paths in `.cargo/config.toml` |
| RSK-02 | Agent shell desktop isolation (`WinSta0\exebox-*` vs `WinSta0\Default`) blocks observing `Progman`/`SHELLDLL_DefView`/`Win+D` | High | High | Detect desktop session; attach `WinSta0\Default` via `OpenDesktop("Default")` + `SetThreadDesktop` in live verification harnesses |
| RSK-03 | Windows 11 26H2 raised `Progman` child-`WorkerW` hierarchy differs from Windows 10 top-level `WorkerW` | High | Confirmed | Never hard-code `HWND` hierarchy; detect `Progman` children (`SHELLDLL_DefView`, child `WorkerW`) at runtime across Win10/Win11 (`ADR-0001`) |
| RSK-04 | Desktop icon hiding fails to restore user icons on crash, forced kill, or Explorer restart | Critical | Medium | R3 5-scenario matrix (`ADR-0001`), zero-injection `ADR-0008`, `--guard` + startup self-heal + `--restore-defaults` |
| RSK-05 | `SetWinEventHook` accidentally uses in-context hooking or injects callbacks into Explorer | Critical | Low | Permit `WINEVENT_OUTOFCONTEXT` only (`R4`); enforce via `cargo xtask lint-deps` across all `.rs` sources and fail CI on any forbidden flag |
| RSK-06 | Test runs overwrite user's active custom cursor scheme, wallpaper, or desktop settings | High | Medium | Snapshot `HKCU\Control Panel\Cursors`, wallpaper, and desktop registry state before any write; restore transactionally in `Drop` / `--guard` / `--restore-defaults` |
| RSK-07 | Local host lacks `aarch64-pc-windows-msvc` target, ARM64 MSVC C++ tools, `cargo-audit`, `cargo-bloat`, `wix`/`makensis` | Medium | Confirmed | Run local checks on Windows x64 (`cargo deny check`, `fmt`, `clippy`, `doc`, `lint-deps`, `cargo tree -d`, Linux `cargo check`); run full ARM64 cross-check, `cargo bloat`, and `cargo-audit` in GitHub Actions CI (`R7`) |
| RSK-08 | Idle memory (`> 30/50 MB`), wakeup rate (`> 1/s`), or stripped binary size (`> 12 MB`) budget regression | High | Medium | Enforce `opt-level = "s"`, fat LTO, `panic = "abort"`, strip, OS APIs (`IDesktopWallpaper`, WIC, D2D) over heavy crates, frame-on-demand clock, and automated `cargo xtask perf-gate` |
| RSK-09 | Single-monitor `1920x1080 @ 96 DPI` + dedicated GPU baseline hides multi-DPI or iGPU bottlenecks | Medium | High | Conservative CPU frame-time targets (`<= 2 ms`), golden-image DPI scaling tests (`100%/125%/150%/200%`), and `docs/QA.md` manual/VM multi-DPI matrix |
| RSK-10 | Transitive dependency introduces incompatible license or forbidden brand/asset contamination | High | Low | Enforce `MIT OR Apache-2.0` (+ `Unicode-3.0` for `unicode-ident`) via `deny.toml` (`cargo deny check`), track every crate in `docs/DEPENDENCIES.md`, and track every asset in `ASSETS.md` |
