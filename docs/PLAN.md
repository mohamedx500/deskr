# deskr Project Plan

Version: 1.0 (Phase 0 Baseline)
Authoritative Specification: `prompt.md` (§0–§15) and Owner Requirements (`R1–R7`)

## 1. Product Identity, Architecture, and Engineering Governance

- **Product Name**: `deskr` (centralized in `crates/core/src/brand.rs` and `[workspace.metadata.deskr]`).
- **License**: `MIT OR Apache-2.0`, enforced via `deny.toml` and `cargo-deny`.
- **Localization**: English (`en`) default; Arabic (`ar`) first non-English translation with full RTL layout mirroring (`R6`).
- **Process Model**: Single binary (`deskr.exe`) with four execution modes:
  - `--host`: Resident desktop host (boxes, widgets, wallpaper host, island, tray icon, hotkeys, feature modules, per-user named-pipe IPC server). Event-driven only; zero polling loops; zero `timeBeginPeriod`; zero WebView/Electron.
  - `--center`: Control Center UI launched on demand and exiting on close.
  - `--guard`: Minimal watchdog waiting on `--host` process handle (zero CPU) to restore journaled OS state if `--host` terminates unexpectedly.
  - `--worker`: Short-lived runner for heavy one-off jobs (ONNX depth-matte generation, SVG-to-cursor rasterization, wallpaper pre-blur).
  - Additional CLI commands: `--restore-defaults`, `ext new`, `ext validate`, `ext pack`.
- **Layering & Safety Rules**:
  - `app` -> `{host, center, guard, worker}` -> `features` -> `{core, anim, ui-kit, platform, ipc, plugin-api, plugin-host}`; `platform-windows` and `render-*` implement `platform` / `ui-kit` traits.
  - `#![forbid(unsafe_code)]` in every crate except `platform-windows` and `render-*`. Every `unsafe` block requires a `// SAFETY:` comment behind a safe wrapper API.
  - Zero Win32/COM/WinRT dependencies or imports outside `platform-windows` and `render-*`.
  - `SetWinEventHook` (if used) is restricted strictly to `WINEVENT_OUTOFCONTEXT`; the in-context flag is prohibited everywhere in the repository (`R4`), with zero DLL injection or hooking into `explorer.exe` or other processes.
  - Code limits: <= 400 lines per `.rs` file, <= 60 lines per function, `thiserror` in libraries, `anyhow` only in binaries (`crates/app`, `xtask`), zero `unwrap()`/`expect()` outside tests, zero emojis anywhere, original code and permissively licensed assets only.
- **Release Budgets (`prompt.md` §2)**:
  - Idle CPU: `0.0%`, <= 1 wakeup/s average.
  - Private working set: <= 30 MB boxes-only, <= 50 MB with widgets and island, <= 80 MB hard ceiling.
  - Idle GPU: `0%`; animations hold display refresh rate (60–240 Hz) with <= 2 ms CPU per frame.
  - Disk: no idle writes except debounced atomic state saves (<= 1 per 10 s).
  - Network: none unless user enables weather, wallpaper providers, or opt-in update check; zero telemetry.
  - Launch latency: first box visible <= 500 ms warm / <= 1 s cold.
  - Core executable size: <= 12 MB stripped (optional components such as the Phase 3 ML matting model and extra codecs install on demand; never bundled into the core executable).

## 2. Spike Schedule and Gate Matrix

| Spike | Timing | Scope | ADR Artifact | Gate Condition |
|---|---|---|---|---|
| **S1** (+ R3) | Phase 0 (M0.2) | Desktop-layer per-pixel-alpha window (`Win+D`, Task View, Explorer restart `TaskbarCreated`, mixed DPI, Win10/11 child-`WorkerW` runtime detection, `WINEVENT_OUTOFCONTEXT` only, `WinSta0\Default` boundary), plus 5-scenario R3 desktop icon restoration verification | `docs/adr/0001-s1-desktop-layer-and-icon-restoration.md` | Must pass before Phase 1; desktop-icon hiding enabled ONLY if all 5 restoration scenarios succeed reliably without file or permanent setting loss |
| **S2** | Phase 0 (M0.3) | Renderer comparison: (A) Direct2D/DirectWrite + DirectComposition (`windows-rs`), (B) CPU `tiny-skia` + layered windows, (C) Slint software renderer (checking license vs `MIT OR Apache-2.0`) on idle memory, 144 Hz frame smoothness (<= 2 ms CPU/frame), per-pixel alpha on desktop-layer, text + Arabic RTL, Linux portability | `docs/adr/0002-s2-renderer-selection.md` | Must pass before Phase 1 |
| **S3** | Phase 0 (M0.4) | Icon pipeline (`IShellItemImageFactory` + thumbnail/bounded LRU cache + DPI scaling) and OLE drag-and-drop with Explorer (move/copy/link modifiers, drop onto program tile) | `docs/adr/0003-s3-icon-pipeline-and-ole-dnd.md` | Must pass before Phase 1 |
| **S6** | Phase 0 (M0.5) | Honest release-build `cargo xtask perf-gate` harness measuring private working set, commit, CPU%, wakeups/s, and GPU engine utilization across scripted idle/animation/load scenarios (no `EmptyWorkingSet` tricks) | `docs/adr/0004-s6-perf-gate-harness.md` | Must pass before Phase 1; feeds Phase 0 Report |
| **S4** | Just-in-time immediately before Phase 2 | Wallpaper host window compositing wallpaper -> text -> subject cut-out depth matte on one image | `docs/adr/0005-s4-wallpaper-host-and-depth-matte.md` | Must complete before Phase 2 implementation begins (`R2`) |
| **S5** | Just-in-time immediately before Phase 5 | Extension script runtime selection: Lua (`mlua`) vs Rhai vs WASM (`wasmi`) on binary size, startup latency, memory, CPU/memory quota sandbox, and author ergonomics | `docs/adr/0006-s5-extension-runtime.md` | Must complete before Phase 5 implementation begins (`R2`) |

## 3. Work Breakdown (Phases 0–6)

### Phase 0: Foundation, Scaffold, and Core Spikes (Strictly Before Phase 1)
- **M0.1 Plan, Git, Workspace, `xtask`, CI Scaffold**:
  - Initialize Git on `main`; create `.gitignore`, `.cargo/config.toml`, `rust-toolchain.toml`, `clippy.toml`, `LICENSE-MIT`, `LICENSE-APACHE`, `deny.toml`, `README.md`, `ASSETS.md`, `CHANGELOG.md`, `docs/DEPENDENCIES.md`, and `docs/PLAN.md`.
  - Scaffold all 16 `crates/*` crates + `xtask` + `Cargo.lock` + per-crate `README.md`s with `deskr_core::brand` centralizing product identity.
  - Implement `xtask` subcommands: `run`, `perf-gate` (Phase 0 size check baseline), and `lint-deps` (DAG, `#![forbid(unsafe_code)]`, WinEvent flag, Win32 import isolation) with unit tests.
  - Configure `.github/workflows/ci.yml` for Windows x64 (including `cargo bloat --release -p deskr --crates` and `cargo tree -d`), Windows ARM64 cross-check, and Linux platform-agnostic crate checks/tests (`R7`).
- **M0.2 Spike S1 + R3 Desktop Restoration Verification**:
  - Runtime detection of `Progman` / `SHELLDLL_DefView` / child-`WorkerW` vs sibling-`WorkerW` hierarchy across Windows 10/11; per-pixel-alpha desktop-layer window surviving `Win+D`, Task View, Explorer restart (`TaskbarCreated`), and mixed DPI.
  - Execute and record R3 5-scenario desktop icon restoration matrix: (1) normal shutdown, (2) forced host termination, (3) Explorer restart, (4) `--guard` recovery, (5) subsequent launch. Record `docs/adr/0001-s1-desktop-layer-and-icon-restoration.md`.
- **M0.3 Spike S2 Renderer Comparison**:
  - Benchmark D2D/DWrite/DComp, `tiny-skia` layered, and Slint software renderer against §2/§4 criteria including Arabic RTL text rendering and license compatibility. Update `render-*` crate if needed and record `docs/adr/0002-s2-renderer-selection.md`.
- **M0.4 Spike S3 Icon Pipeline & OLE Drag-and-Drop**:
  - Prototype `IShellItemImageFactory`, thumbnail/bounded LRU cache, DPI-crisp rendering, and OLE D&D with Explorer. Record `docs/adr/0003-s3-icon-pipeline-and-ole-dnd.md`.
- **M0.5 Spike S6 `perf-gate` Harness & Phase 0 Report**:
  - Upgrade `cargo xtask perf-gate` with honest release-build measurement via safe `deskr-platform-windows` metrics APIs, record `docs/adr/0004-s6-perf-gate-harness.md`, run all Phase 0 gates, and publish `docs/reports/phase-0.md` (§13).

### Phase 1: Boxes MVP (§4, §5.1, §6, §8, §11)
- Embedded store ADR (SQLite vs Rust KV); `Box -> Tabs -> Items` model (file ID with path fallback, rename tracking, missing-item cleanup).
- `config.toml` (schema-validated, hot reload) and `motion.toml`; debounced atomic writes (<= 1/10 s) with last-known-good backup; `portable.flag` portable mode.
- Tab sources: manual, folder portal (live view, filters, optional recursion), rule-based (extension, type, name pattern, date, size); all 9 sort modes (§3); in-box instant filter; canonical `Pictures` + `Videos` tab demo.
- Desktop integration per S1 ADR, inbox rule routing (including Public Desktop), desktop-layer window lifecycle (`Win+D`, Task View, virtual desktops, Explorer restart, display/DPI/topology changes, sleep/resume, RDP, UAC secure desktop).
- Reliability: single-instance named mutex, per-user ACL named-pipe IPC (`\\.\pipe\deskr-<sid>-v1`), `--guard` watchdog, journaled state restoration, self-heal on startup, Safe Mode after 3 crashes within 5 minutes, `--restore-defaults`, rotating local logs/dumps + diagnostic report.
- Interactions & UI: OLE D&D, multi-select, keyboard navigation, inline rename, `IContextMenu` + deskr menu, drop-on-program-tile, interruptible `anim` springs, double-click desktop hide/show, global hotkeys, cursor-away fade, lazy `IShellItemImageFactory` + bounded LRU icon cache, tray icon, autostart toggle, `--center` Control Center skeleton + <= 3-step first-run flow.
- Packaging & Exit Gate: per-user non-admin installer + portable `.zip`, passing demo script, `perf-gate` green, `CHANGELOG.md`, `docs/reports/phase-1.md`, tagged runnable build.

### Pre-Phase 2 JIT Gate: Spike S4 (`R2`)
- Execute Spike S4 (wallpaper host compositing wallpaper -> text -> subject cut-out on one image) and record `docs/adr/0005-s4-wallpaper-host-and-depth-matte.md` before Phase 2 coding starts.

### Phase 2: Look and Feel (§3, §4, §5.2, §5.6, §5.7)
- Box appearance: per-box color, active and cursor-away transparency, title font, title visibility modes (`always`, `mouseover`, `never`, tab mode), cached pre-blurred wallpaper crop frosted glass.
- Wallpapers: static per monitor (OS wallpaper API when plain), slideshow (interval, time of day, login, cross-fade), day/night sets, hardware-decoded Media Foundation video (30 fps cap, muted default), local folders, drag-and-drop import, official providers (Unsplash, Pexels, NASA APOD with ToS/attribution), mandatory auto-pause (0% CPU/GPU, decoder released).
- Cursors: all Windows cursor roles, `.cur`/`.ani` and SVG rasterized per DPI via `--worker`, live preview, per-role override, size scaling, export/share, transactional snapshot & multi-path restore, stretch per-app profiles / ripple / spotlight.
- Themes & Personalization: `.deskrtheme` zip bundle + one-click apply/revert, user-mode taskbar & desktop icon settings, interoperability ADR for external tweaking tools, parser fuzz targets (images, cursors, themes), Phase 2 demo, `perf-gate`, tag, `docs/reports/phase-2.md`.

### Phase 3: Widgets and Depth-Effect Clock (§5.3, §5.4)
- Widget host (manifest + declarative layout + data bindings, ref-counted demand/event-driven shared providers, single-process rendering).
- Built-in widgets: Clock (digital, analog skins, world clocks), Date/Calendar (ICS import), Weather (Open-Meteo, 30–60 min refresh, offline cache, opt-in location), System monitor (<= 1 Hz while visible via `GetSystemTimes`, `GlobalMemoryStatusEx`, IP Helper, PDH incl. GPU Engine), Notes, Pomodoro/Timer, Media controller, Quick links, Picture frame.
- Depth-effect clock: one-shot ONNX salient-object/matting inference inside `--worker` (load/infer/exit; optional ML model and extra codecs downloaded on demand only when enabled by the user per §2) + manual PNG matte override + cached matte, wallpaper -> text -> subject compositing, minute-boundary redraw (1 Hz only when seconds shown), variable fonts, auto-contrast, vertical/horizontal layouts, Latin and Arabic-Indic numerals, low-confidence fallback, Phase 3 demo, `perf-gate`, tag, `docs/reports/phase-3.md`.

### Phase 4: Island (§5.5)
- Top-center floating pill (`hidden`, `compact`, `minimal`, `expanded`) with interruptible spring morphing, non-focus-stealing behavior, and click-through outside the pill.
- Live Activity API (priority, queueing, lifetimes, actions) + built-in activities: SMTC Media, Timer/Stopwatch/Pomodoro, Battery/charging, Volume/brightness, Calendar event, Mic/camera-in-use indicator, Bluetooth connect/battery, File shelf (drag-and-drop parking), Quick launcher entry; investigate Windows notifications & copy/download progress plus opt-in experimental native volume OSD hiding.
- Rules (fullscreen/presentation/game DND, per-app allow list, auto-hide, multi-monitor, user ordering), Phase 4 demo, `perf-gate`, tag, `docs/reports/phase-4.md`.

### Pre-Phase 5 JIT Gate: Spike S5 (`R2`)
- Benchmark Lua (`mlua`) vs Rhai vs WASM (`wasmi`) on binary size, startup latency, RAM, CPU/memory quota sandbox, and author ergonomics; record `docs/adr/0006-s5-extension-runtime.md` before Phase 5 coding starts.

### Phase 5: Extensions, Search/Launcher, Private Boxes, and Smart Tabs (§5.1, §5.8, §5.9)
- Semver `deskr-plugin-api`, `docs/PLUGIN_API.md`, manifest JSON Schema, 7 extension types, `.deskrext` zip / folder packaging, deny-by-default permissions UI, CPU/memory quotas & suspension when UI is hidden, crash isolation, 3 example extensions (widget, island activity, theme), CLI `ext new`/`ext validate`/`ext pack`, manifest fuzz targets.
- Global hotkey launcher (apps, Windows Search index, box items, settings, extension commands; zero custom indexer).
- Private boxes (`UserConsentVerifier` Windows Hello + optional vault folder encryption + plain threat-model disclosure).
- Smart tabs (`recent`, `most used`), Phase 5 demo, `perf-gate`, tag, `docs/reports/phase-5.md`.

### Phase 6: Hardening, Accessibility, Localization, Packaging, and v1.0 RC (§6, §10, §11, §12, R6, R7)
- Full keyboard navigation, AccessKit/UIA names and roles, >= 4.5:1 contrast, OS motion/transparency/high-contrast/text-scaling respect, English + Arabic RTL layout mirroring (`R6`).
- Test suite completeness: unit tests, `proptest` invariants, IPC/persistence integration tests, parser fuzzing, `criterion` benchmarks, golden-image tests (light, dark, high contrast, RTL Arabic, multiple DPIs).
- Documentation & OSS readiness: `docs/DESIGN.md`, `docs/ARCHITECTURE.md`, `docs/QA.md`, Linux feasibility ADR (Wayland `layer-shell` / GNOME compositor limitation), `README.md` with demo GIFs, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, issue/PR templates, good first issues list.
- Release deliverables: portable `.zip` with `portable.flag`, non-admin per-user MSI (WiX or equivalent), `winget` manifest, SHA256 checksums, SBOM (`cargo-cyclonedx` / `cargo-about`), opt-in signed GitHub Releases update check, signing workflow docs, final `perf-gate` green, `docs/reports/phase-6.md`, v1.0 RC tag.

## 4. Risk Register

| ID | Risk | Impact | Likelihood | Mitigation |
|---|---|---|---|---|
| RSK-01 | OneDrive sync locks on `target/` causing `link.exe` LNK1104 / PDB lock errors and quota bloat | High | High | Keep `CARGO_TARGET_DIR` outside OneDrive (e.g. `%USERPROFILE%\.cache\deskr-target`) in dev scripts and `README.md` without hardcoding machine paths in `.cargo/config.toml` |
| RSK-02 | Agent shell desktop isolation (`WinSta0\exebox-*` vs `WinSta0\Default`) blocks observing `Progman`/`SHELLDLL_DefView`/`Win+D` | High | High | Detect desktop session in S1/S2/S3/S6; test `OpenDesktop("Default")` + `SetThreadDesktop` or coordinate interactive `WinSta0\Default` verification for desktop-layer spikes |
| RSK-03 | Windows 11 26H2 raised `Progman` child-`WorkerW` hierarchy differs from Windows 10 top-level `WorkerW` | High | Confirmed | Never hard-code `HWND` hierarchy; detect `Progman` children (`SHELLDLL_DefView`, child `WorkerW`) at runtime and verify across Win10/Win11 in Spike S1 |
| RSK-04 | Desktop icon hiding fails to restore user icons on crash, forced kill, or Explorer restart | Critical | Medium | R3 5-scenario test matrix in Spike S1; journal original state before modification; `--guard` + startup self-heal + `--restore-defaults`; do not ship hiding unless proven reliable |
| RSK-05 | `SetWinEventHook` accidentally uses in-context hooking or injects callbacks into Explorer | Critical | Low | Permit `WINEVENT_OUTOFCONTEXT` only (`R4`); enforce via `cargo xtask lint-deps` across all `.rs` sources and fail CI on any forbidden flag |
| RSK-06 | Test runs overwrite user's active custom cursor scheme or desktop settings | High | Medium | Snapshot `HKCU\Control Panel\Cursors` and desktop registry state before any write; restore transactionally in `Drop` / `--guard` / `--restore-defaults` |
| RSK-07 | Local host lacks `aarch64-pc-windows-msvc` target, ARM64 MSVC C++ tools, `cargo-audit`, `cargo-bloat`, `wix`/`makensis` | Medium | Confirmed | Run local checks on Windows x64 (`cargo deny check`, `fmt`, `clippy`, `doc`, `lint-deps`, `cargo tree -d`, Linux `cargo check`); run full ARM64 cross-check, `cargo bloat`, and `cargo-audit` in GitHub Actions CI (`R7`) and provision packaging tools before Phase 1 release |
| RSK-08 | Idle memory (> 30/50 MB), wakeup rate (> 1/s), or stripped binary size (> 12 MB) budget regression | High | Medium | Enforce `opt-level = "s"`, fat LTO, `panic = "abort"`, strip, OS APIs over heavy crates, frame-on-demand clock, and automated `cargo xtask perf-gate` in Phase 0 (S6) and CI |
| RSK-09 | Single-monitor `1920x1080 @ 96 DPI` + dedicated GPU hardware baseline hides multi-DPI or iGPU bottlenecks | Medium | High | Use conservative CPU frame-time targets (<= 2 ms), golden-image DPI scaling tests (`100%/125%/150%/200%`), and `docs/QA.md` manual/VM multi-DPI matrix |
| RSK-10 | Transitive dependency introduces incompatible license or forbidden brand/asset contamination | High | Low | Enforce `MIT OR Apache-2.0` (+ `Unicode-3.0` for `unicode-ident`) via `deny.toml` (`cargo deny check`), track every crate in `docs/DEPENDENCIES.md`, and track every asset in `ASSETS.md` |
