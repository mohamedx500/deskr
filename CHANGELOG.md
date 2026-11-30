# Changelog

All notable changes to `deskr` are documented in this file. The format follows Keep a Changelog, and the project adheres to Semantic Versioning.

## [Unreleased]

## [1.0.0] - 2026-11-30

Phase 4: Hardening, Win32 UI Automation, Multi-DPI WARP Goldens, Opt-In Signed Updates, Packaging & `v1.0.0` Release (`phase-4` and `v1.0` tags).

### Added
- **Win32 UI Automation & Keyboard Polish (`M4`)**: Lightweight server-side COM `IRawElementProviderSimple` (`WM_GETOBJECT` / `UiaRootObjectId`) across `DesktopLayerWindow` (`DesktopBox` -> `UIA_GroupControlTypeId`, `DesktopWidget` -> `UIA_PaneControlTypeId`) and `CenterWindow` (`ControlCenter` -> `UIA_WindowControlTypeId`) with live English and Arabic localized names/roles (`m4_a11y_and_golden_windows`), plus Control Center keyboard focus auto-scroll-into-view and `PageUp`/`PageDown`/`Home`/`End` scrolling.
- **Expanded Multi-DPI WARP Golden Suite & Criterion Benchmarks**: `D2dRenderer::render_scene_offscreen_bgra` and Direct2D WARP golden tests across empty drop-zone Boxes, populated Boxes, all 4 Core Widgets (including analog Clock and `.ics` agenda), and all 6 Control Center tabs + First-Run Wizard in Light, Dark, High Contrast, `en` LTR, `ar` RTL, and `96 / 120 / 144 / 192` DPI (`100% / 125% / 150% / 200%`), exported golden UI screenshots (`docs/screenshots/`), and release Criterion benchmarks (`44.7 ns` snap, `2.09 us` 1,000-slot layout, `6.56 ns` spring step, `4.79 us` 1,000-item RTL scene).
- **Opt-In Signed GitHub Releases Update Checker**: `general.check_for_updates` (`false` by default; zero network activity when disabled), pure-Rust FIPS 180-4 SHA-256 + `UpdateManifest` validator (`https://github.com/` enforcement, SemVer comparison, `fuzz_update_manifest`), `WinHTTP` TLS 1.2/1.3 HTTPS transport, Windows CNG (`BCryptVerifySignature`) NIST P-256 ECDSA signature verification, and localized `Settings` controls (`en` + `ar` RTL).
- **Linux Wayland Feasibility ADR, QA Matrix & Open-Source Governance**: `docs/adr/0012-linux-wayland-desktop-layer-feasibility.md` (`zwlr_layer_shell_v1` vs GNOME `Mutter`), `docs/QA.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md` (with SignPath Authenticode release signing guide), `.github/` issue/PR templates, `docs/GOOD_FIRST_ISSUES.md`, and `README.md` with rendered GIF/PNG previews.
- **`v1.0.0` Release Packaging & `winget` Manifests**: External `assets/` (`8` `MIT` cursor themes + `17` `CC0-1.0` wallpapers + `THIRD_PARTY_ASSETS.md`) bundled alongside `deskr.exe` (`3.937 MB`) in `portable.zip` and per-user installers (`WiX`, `NSIS`, `IExpress`) with clean uninstall `--restore-defaults` smoke tests, CycloneDX SBOM, `SHA256SUMS.txt`, `packaging/winget/` v1.6.0 manifests, 10-minute `cargo xtask perf-gate --soak` verification (`0/600` idle wakeups, `0.0024%` CPU, `0.0000%` GPU, `0` disk writes), and `docs/reports/phase-4.md`.
- **Reconciled 5-Tier Opaque-Box E2E Suite & Adversarial Hardening (`M-Final`)**: Standalone 7-crate E2E workspace (`tests/e2e/`, `#![forbid(unsafe_code)]`, `MIT OR Apache-2.0`) covering all 15 v1.0 features (`F1`–`F14` + `F19`) across **213 live opaque-box test cases** (`90` Tier 1 happy-path + `90` Tier 2 boundary/recovery + `15` Tier 3 pairwise + `8` Tier 4 real-world workloads + `10` Tier 5 adversarial IPC/parser/crash/safety tests), achieving **213/213 passed (`0` skipped, `0` failed)** under `deskr-e2e-runner --phase all --strict` with complete headless host isolation (`DESKR_TEST_HEADLESS_DESKTOP=1`, `DESKR_PUBLIC_DESKTOP_DIR`).

## [0.3.0] - 2026-11-30

Phase 3: Core Widgets, Curated Open-Source Asset Library & Modern Control Center UX (`phase-3` tag).

### Added
- **Single-Process Core Widget Host & 4 Core Widgets (`M3`)**: Demand/event-driven `WidgetHost` (`Feature` lifecycle contract, `0` overhead when disabled, minute-aligned `TimeProvider` wakeups unless seconds are shown) hosting strictly **4 v1.0 Core Widgets**: **Clock** (digital, analog skins, world-clock offset), **Date/Calendar** (memory-safe RFC 5545 `.ics` `VEVENT` parser with folded-line and timezone support), **Notes** (inline focus/edit/save), and **Pomodoro/Timer** (`toggle_run`, `reset`, `skip_phase`), rendered via Direct2D/DirectComposition in both English LTR and Arabic RTL, plus `fuzz_ics` and `fuzz_widget_manifest` parser fuzz targets.
- **Curated Permissive Open-Source Asset Library (`assets/`)**: External `assets/cursors/` (`8` complete 17-role `MIT`-licensed `.cur`/`.ani` packs = `136` cursor files with per-pack `LICENSE` and `pack.toml`), `assets/wallpapers/` (`17` `CC0-1.0` wallpapers with Day/Night pairs), `6` curated library themes (`fluent_calm`, `slate_dark`, `paper_light`, `nordic_mist`, `desert_dusk`, `emerald_canopy`), full attribution in `assets/THIRD_PARTY_ASSETS.md` and `ASSETS.md`, and `OnceLock`-cached runtime asset discovery keeping `deskr.exe` lightweight (`3.895 MB`).
- **Modern Windows 11 Control Center (`--center`) & Preview-Before-Apply Galleries**: Section frames, geometric navigation rail (`Boxes`, `Wallpapers`, `Themes`, `Widgets`, `Cursors`, `Settings`), instant cross-tab settings search (`/`), proportional body scrollbar, bounded 160-entry WIC/Win32 `CenterThumbCache` (`decode_wallpaper_thumbnail` and dual-pass alpha `decode_cursor_file_bitmap`), and live preview-before-apply stages across **Cursors** (`6`-role split Light/Dark preview stage, `Active` vs `Previewing` badge, one-click Windows default restore), **Wallpapers** (hero preview + Day/Night inset + gallery cards), **Themes** (miniature desktop composition preview + presets), and **Widgets** (4-widget visual catalog before adding).
- **Phase 3 E2E, Demo & `widgets_4core` Perf Gate**: Compiled-binary `e2e_phase3_windows` test, `scripts/demo-phase-3.ps1`, `s6_spike --mode widgets-4core` (`15.565 MB` PWS vs `50.0 MB` budget, `0.783 ms` frame p95, `0.0260%` idle CPU, `0` disk write ops), and `docs/reports/phase-3.md`.

### Changed
- **Empty-by-Default Boxes & Manual Organization**: Set `boxes.auto_route_desktop_to_inbox = false` and `general.hide_desktop_icons = false` by default so newly created Boxes start empty and `Inbox` is never auto-populated with the user's Desktop icons unless explicitly enabled.
- **Manual Drag-and-Drop Shortcut Support**: Enabled hidden/system `.lnk` and `.url` shortcut ingestion during explicit user OLE drag-and-drop onto Desktop Boxes.

### Fixed
- **Unbounded Box Scrolling & Interactive Scrollbar**: Replaced the fixed `2000 DIP` scroll ceiling with dynamic content-height scroll clamping (`compute_max_scroll_dip`), added interactive scrollbar track/thumb dragging, and added keyboard focus scroll-into-view.
- **Desktop Icon Replacement Safety (`reconcile_desktop_icon_safety`)**: Prevented native Windows desktop icons from ever being hidden unless replacement Box surfaces are created, visible, and Direct2D-rendered without error, automatically restoring native desktop icons immediately on surface initialization or render failure.

## [0.2.0] - 2026-11-29

Phase 2: Look & Feel — Box Appearance, Local Wallpapers, Custom Cursors & `.deskrtheme` Bundles (`phase-2` tag).

### Changed
- Refined v1.0 product scope to prioritize core Desktop Boxes, Windows Desktop integration, Control Center, Themes/Cursors, Local Wallpapers (`IDesktopWallpaper`), 4 Core Widgets (Clock, Date/Calendar, Notes, Pomodoro), Accessibility, Arabic RTL, and Installer/Update reliability; deferred Island, Extensions (`S5`), Global Search, Private Boxes, Smart Tabs, video/shader/depth-matte wallpapers, online wallpaper providers, Depth-Effect Clock, and Weather/SysMon/Media/PictureFrame/QuickLinks widgets to post-v1.0.
- Updated `docs/PLAN.md`, `docs/ARCHITECTURE.md`, `docs/DESIGN.md`, `docs/DEPENDENCIES.md`, `README.md`, crate `README.md`s, and `.github/workflows/ci.yml` to reflect the 15-crate active workspace and revised v1.0 roadmap (`M0` -> `M1` -> `M2-S4-Doc` -> `M2` -> `M3` -> `M4` -> `M-Final`).

### Added
- Preserved all measured Spike S4 empirical findings (Win11 26H2 `OwnedPopup` vs `ChildBehindDefView` Z-order/DComp/`PrintWindow`/`Win+D`/`WM_DPICHANGED`/`TaskbarCreated` behavior, `0.0%` idle CPU/GPU, `0` wakeups, `23.84 MB` PWS, `71.6%` cropped cutout staging savings, `--worker` `84.4 ms` / `29.46 MiB` peak WS) in `docs/adr/0009-s4-wallpaper-host-research.md`.
- **M2.1 Box Appearance & Frosted Glass**: Per-box color, active/cursor-away opacity, title font family/size, title visibility modes (`always`, `mouseover`, `never`, `in_tab_mode`), and cached `--worker` WIC pre-blurred wallpaper frosted-glass backdrop.
- **M2.2 Local Wallpapers Engine (`IDesktopWallpaper`)**: Static per-monitor (`Fill`, `Fit`, `Stretch`, `Tile`, `Center`, `Span`), local slideshow (`IntervalSecs`, `TimeOfDayHours`, `OnLogin`, deterministic shuffle), and Day/Night sets backed by Windows `IDesktopWallpaper` (`0` resident image RAM/GPU), local folder/path import + Control Center `WM_DROPFILES` / `IFileOpenDialog` import, mandatory event-driven auto-pause (`fullscreen`, `covered_desktop`, `battery_saver`, `screen_off_or_locked`, `remote_session`, `user_idle` with `GUID_SESSION_USER_PRESENCE` + `UserIdle`-only `RIDEV_INPUTSINK` resume and `0` timers while paused), transactional `journal.json` capture and multi-path restore (`exit`, `--guard`, startup self-heal, `--restore-defaults`, incl. solid-color desktop clear), and localized `Wallpapers` tab in Control Center (`en` + `ar` RTL).
- **M2.3 Custom Cursors, `--worker` SVG Rasterizer & Multi-Path Restore**: All 17 Windows cursor roles (`Arrow` through `Pin`/`Person`), memory-safe `.cur`/`.ani` validator + multi-DPI `.cur` encoder, pure-Rust 4x-supersampled SVG cursor rasterizer executed in `--worker --job cursor-svg:<manifest>`, built-in `deskr_vector` pack + pack import/export + per-role overrides, opt-in per-app foreground cursor profiles (`ADR-0011`, `WINEVENT_OUTOFCONTEXT`), strict `LoadCursorFromFileW` pre-flight check so the pointer is never left invisible, transactional `HKCU\Control Panel\Cursors` snapshot & 6-path restore (`exit`, `--guard`, startup self-heal, tray, Control Center button, `--restore-defaults`), opt-in zero-hook `RIDEV_INPUTSINK` click-ripple & spotlight overlays (`0` windows/timers when off), and localized `Cursors` tab in Control Center (`en` + `ar` RTL).
- **M2.4 `.deskrtheme` Bundles, User-Mode Personalization, `ADR-0010` & Parser Fuzzers**: Pure-Rust memory-safe PKZIP `.deskrtheme` reader/writer with CRC-32 + zip-bomb/traversal protection and custom cursor-pack bundling, built-in theme presets (`fluent_calm`, `slate_dark`, `paper_light`) with live preview card, `.deskrtheme` import/export, one-click apply, and per-box revert, documented user-mode taskbar & desktop-icon tweaks (`TaskbarAl`, `SHAppBarMessage(ABM_SETSTATE)`, `EnableTransparency`, `Desktop\IconSize`, `WindowMetrics\IconSpacing`) with selective per-field `journal.json` capture & multi-path restore, `docs/adr/0010-system-personalization-and-mod-interop.md`, Phase 2 parser fuzz targets (`fuzz_preblur`, `fuzz_cursor`, `fuzz_svg_cursor`, `fuzz_theme` + `proptest` suites), and localized `Themes` tab in Control Center (`en` + `ar` RTL).
- **M2.5 Phase 2 Integration, Demo, E2E Suite & Report**: Compiled-binary `e2e_phase2_windows` integration test, runnable isolated Phase 2 demo (`cargo xtask demo`, `scripts/demo-phase-2.ps1`), Control Center `200%` `text_scale_factor` dynamic scroll clamping and WCAG `>= 4.5:1` contrast verification across all 5 active tabs (`en` + `ar` RTL), and `docs/reports/phase-2.md` verified against all §2 release `perf-gate` budgets (`3.439 MB` binary, `23.126 MB` idle PWS, `0.0000%` idle CPU/GPU, `0.000/s` wakeups).

### Fixed
- Fixed `Create Box` across desktop box context menus (`WM_RBUTTONUP` forwarding to `DefWindowProcW`), header `...` menu buttons (deferred release after mouse capture release), empty-desktop right-click (`WS_EX_LAYERED` `alpha = 1` backdrop hit-testing), deterministic box Z-order restacking above older boxes and backdrop, and `--center` Control Center host auto-launch, selection, and WCAG-checked status banners.
- Isolated all Windows integration and WARP rendering test surfaces off-screen (`(-32000, -32000)` / `DESKR_TEST_HEADLESS_DESKTOP=1`), gated `Win+D` (`IShellDispatch4::ToggleDesktop`) behind `DESKR_LIVE_WIND_TEST=1` so `cargo test` never minimizes user windows or displays stray boxes, and isolated `--guard` / `--restore-defaults` logs to test directories.

### Removed
- Removed unused deferred scaffolding for Extensions (`crates/plugin-api`, `crates/plugin-host`, `ext` CLI commands, `EXT_EXTENSION`, `PluginHost::default()`, `ExtensionKind`/`PluginHostError` coupling in `deskr-features`), Island (`SpringProfiles::island_morph`), and uncommitted S4 depth-matte / `WallpaperHostWindow` prototype files while retaining `deskr-worker` (`--worker`) for Phase 2 SVG-to-cursor rasterization and wallpaper pre-blur.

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
