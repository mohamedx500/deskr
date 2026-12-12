# Deskr Architecture (`v1.0.0`)

Deskr is a lightweight, modular Windows desktop organization and styling suite written in Rust (`edition = 2024`, `MIT OR Apache-2.0`) paired with an ephemeral Tauri 2 + Svelte 5 Control Center. It separates pure domain models, animation math, UI scene construction, and OS/Win32 integration behind strict compile-time dependency and safety boundaries.

---

## 1. Process Topology & Crate DAG

### Core Engine (`deskr.exe`) and Companion Binaries

1. **`deskr.exe --host`**: Resident desktop-layer engine (`WindowsDesktopManager`, `D2dRenderer`, `PortalInboxCoordinator`, `WindowsTrayIcon`, `WindowsHotkeyHost`, `WindowsIpcServer`, `LifecycleMonitor`, local static & Media Foundation live wallpapers, cursors, themes, and 4 single-process core widgets). Single UI thread + bounded worker pools (`IconWorkerPool`, `WatcherCoalescer`); purely event-driven (`MsgWaitForMultipleObjectsEx` with `INFINITE` idle wait).
2. **`deskr-center.exe`** (Tauri 2 + Svelte 5, with `deskr.exe --center` pure-Rust Direct2D fallback when WebView2 is absent): Ephemeral Control Center that automatically starts `deskr.exe --host` on launch, communicates over `\\.\pipe\deskr-<sid>-v1`, and exits cleanly when closed so zero UI memory stays resident.
3. **`deskr.exe --guard`**: Minimal zero-CPU watchdog waiting on `--host`'s process handle and clean-exit named event; restores journaled OS state and records crash timestamps if `--host` terminates abnormally.
4. **`deskr.exe --worker`**: Short-lived background runner for heavy one-off tasks (SVG-to-cursor rasterization and cached wallpaper pre-blur for box frosted glass), exiting immediately on completion.
5. **`deskr_xaml_styler.dll`** (`apps/xaml-styler/`): Windows 11 (`22621+`) opt-in Taskbar and Start Menu XAML visual styler using Microsoft's documented `InitializeXamlDiagnosticsEx` + `IVisualTreeService3` APIs, build-aware external `profiles.json` selectors with CFR fallback, and an automatic 30-second 2-crash circuit breaker.
6. **`deskr_shell_menu.dll`** (`apps/shell-menu/`): Native Windows 11 `IExplorerCommand` desktop context menu extension registered via MSIX `windows.fileExplorerContextMenus` (Store) or Sparse MSIX / `HKCU` fallback (standalone).
7. **CLI commands**: `--restore-defaults` (via running host IPC or offline journal) and `--shutdown` (graceful engine + styler teardown used by uninstallers and the standalone auto-updater).

### 15-Crate Workspace DAG (`xtask/src/lint_rules.rs`)

```text
                       deskr (crates/app)
        +--------+-------+-------+-------+---------+
        |        |       |       |       |         |
     deskr-   deskr-  deskr-  deskr-  deskr-    deskr-
      host    center   guard  worker  platform- render-
        |        |       |       |     windows    d2d
        +---+----+       |       |        |        |
            |            |       |        |        |
        deskr-features   |       |        |        |
        |   |   |        |       |        |        |
        |   |  deskr-ipc +-------+--------+        |
        |   |            |                         |
        |  deskr-ui-kit  +-------------------------+
        |   |        |
        | deskr-anim |
        |     |      |
        +--+--+------+-- deskr-platform <--- deskr-platform-linux
           |                 |
           +---> deskr-core <+

  xtask (standalone governance, demo, perf-gate, packaging CLI)
  fuzz/ (excluded Cargo package: fuzz_config, fuzz_motion, fuzz_preblur, fuzz_cursor, fuzz_svg_cursor, fuzz_theme)
```

---

## 2. Crate & Safety Boundaries

Enforced automatically on every check by `cargo xtask lint-deps`:

| Crate | Role | `unsafe` Policy | Win32 Imports | Max File / Fn Lines |
|---|---|---|---|---|
| `deskr-core` | Pure `Box->Tabs->Items`, snapshots, sort/filter/rules, layout/topology, config/motion, journal, PII diagnostics | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-anim` | Interruptible springs, `MotionClock`, bounded easings | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-ui-kit` | Design tokens, LTR/RTL geometry mirroring, scene graph, hit-testing, backend trait | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-platform` | Pure OS abstraction traits (`DesktopHost`, `FileWatcher`, `IconProvider`, `IpcServer/Client`, `JournalStore`, `TrayHost`, etc.) | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-platform-linux` | Compiling platform trait stubs for Linux CI verification | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-ipc` | `[u32 LE][UTF-8 JSON]` framing, `MAX_FRAME_BYTES = 1 MiB`, SID SDDL builder | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-features` | Built-in `Feature` lifecycle contract, boxes, persistence, icon cache, i18n, logging (plus Phase 2–3 wallpapers, cursors, themes, 4 core widgets) | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker`, `deskr`, `xtask` | Mode state machines, CLI dispatch, governance/demo/packaging | `#![forbid(unsafe_code)]` | Forbidden | `<= 400` / `<= 60` |
| `deskr-platform-windows` | Exclusive boundary for Win32, COM, shell, `ReadDirectoryChangesW`, OLE D&D, hooks, pipes, tray, metrics | Permitted behind safe wrappers with `// SAFETY:` | Allowed (`windows`, `windows-core`) | `<= 400` / `<= 60` |
| `deskr-render-d2d` | Direct3D 11 / Direct2D / DirectWrite / DirectComposition renderer + WARP & DIB fallbacks | Permitted behind safe wrappers with `// SAFETY:` | Allowed (`cfg(windows)` `windows`, `windows-numerics`) | `<= 400` / `<= 60` |

---

## 3. Storage, Persistence & `portable.flag` (`ADR-0005`)

- **Path Resolution (`crates/core/src/paths.rs`)**:
  - If `DESKR_DATA_DIR` is set, state resolves there (test isolation).
  - Else if `portable.flag` exists beside `deskr.exe`, all state (`config.toml`, `motion.toml`, `deskr.redb`, `journal.json`, `crash_history.json`, `icon_cache/`, `logs/`) redirects into `<exe_dir>/data/`.
  - Otherwise, state resolves to `%LOCALAPPDATA%\deskr\`.
- **Embedded `redb` Store (`crates/features/src/store.rs`)**:
  - `deskr.redb` (`redb 5.0.0`, `512 KiB` cache ceiling) persists `meta` (`schema_version = 1`), `workspace_state`, `snapshots`, and `icon_cache_index`.
  - Atomic `.bak` backup alongside primary, corrupt file quarantine (`*.corrupt.*`), and versioned `v0 -> v1` migrations.
  - `DebouncedPersistence` coalesces document writes to `<= 1` flush per `>= 10s` idle (`flush_now` on suspend, lock, or clean shutdown).
- **OS Restoration Journal Separation**: `journal.json` and `crash_history.json` are stored atomically as human-readable JSON outside `deskr.redb` so `--guard` and `--restore-defaults` can recover OS state even if the main store is corrupt or locked.

---

## 4. Per-User IPC Protocol (`ADR-0006`)

- **Transport (`crates/platform-windows/src/ipc_server.rs`)**: Overlapped Win32 named pipe `\\.\pipe\deskr-<sid>-v1`, bounded to `MAX_IPC_CLIENTS = 8`, created with `PIPE_REJECT_REMOTE_CLIENTS` and SDDL `D:(A;;GA;;;{sid})` restricting access to the current user SID.
- **Framing (`crates/ipc/src/lib.rs`)**: `[len: u32 LE][UTF-8 JSON]` (`IpcEnvelope`), capped at `1 MiB` (`MAX_FRAME_BYTES`).
- **Handshake**: Mandatory `Hello { client_version, min_supported_version, client_mode, pid }` -> `Welcome { server_version, host_pid, safe_mode }` before any mutating or query request is forwarded to `--host`.

---

## 5. Desktop Integration, Process Isolation & Reliability (`ADR-0001`, `ADR-0008`, `R3`, `R4`)

- **Runtime Shell Hierarchy (`desktop_hierarchy.rs`, `lifecycle_classify.rs`)**: Detects `Win11RaisedProgman` (Windows 11 26H2+ where `Progman` hosts both `SHELLDLL_DefView` and `WorkerW`), `ClassicProgman`, and `Win10SplitWorkerW`.
- **Zero-Injection Window Layering**: Boxes are uninjected, owned `WS_POPUP` `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP` windows pinned via `GWLP_HWNDPARENT` and `HWND_BOTTOM`, surviving `Win+D`, Task View, virtual desktops, `TaskbarCreated`, `WM_DPICHANGED`, sleep/resume, RDP, and UAC secure desktop.
- **Out-of-Context Hooks (`R4`)**: `ShellWatcherWindow` uses `SetWinEventHook(..., WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)` strictly on `--host`'s UI thread. In-context WinEvent hooks are absent and banned across the entire repository by `lint-deps`.
- **Empty-by-Default Boxes & Surface-Verified Desktop Icon Safety**: Newly created Boxes start empty (`auto_route_desktop_to_inbox = false`) so users choose what to drag in manually. `GeneralConfig::hide_desktop_icons` defaults to `false`, and even when opted in by the user, `reconcile_desktop_icon_safety` never hides native desktop icons unless replacement Box surfaces are created, visible, and Direct2D-rendered cleanly — immediately restoring native icons if surface creation or rendering fails.
- **Unboxed Icons (`ADR-0008`)**: Rather than injecting into `explorer.exe` to filter individual ListView items, `UnboxedDesktopOverlay` renders clickable unboxed desktop items on a transparent desktop-layer surface when `hide_desktop_icons && unboxed_icons_stay_visible` is active.
- **Single-Process Core Widget Host (`M3`, `widget_host.rs`)**: Hosts strictly the `4` v1.0 built-in widgets (`Clock`, `Date & Calendar` with local RFC 5545 `.ics` agenda, `Notes`, and `Pomodoro`) inside `--host` using shared `D2dRenderer` surfaces, ref-counted minute/1 Hz wall-clock providers (`0` wakeups when disabled/idle), and `<= 50 MB` total PWS budget.
- **External Permissive Asset Library (`assets/`)**: Ready-made open-source `MIT` 17-role cursor packs (`assets/cursors/`) and `CC0-1.0` wallpapers (`assets/wallpapers/`) live outside `deskr.exe` (`assets/THIRD_PARTY_ASSETS.md`), keeping `deskr.exe` lightweight (`~3.5 MB`) while providing rich out-of-the-box visual libraries.
- **Windows Startup & Store Packaging (`autostart.rs`, `autostart_msix.rs`, `package_identity.rs`)**: Automatically detects MSIX package identity via `GetCurrentPackageFullName`. Standalone builds sync both `HKCU\...\Run` and `HKCU\...\Explorer\StartupApproved\Run` under `"Deskr"` with live Windows Task Manager sync; Microsoft Store builds use WinRT `Windows.ApplicationModel.StartupTask` (`DeskrEngineStartupTask`) and automatically disable GitHub self-updating.
- **Repeatable Desktop Double-Click Quick-Hide (`backdrop_window.rs`, `host_unboxed.rs`)**: Keeps the transparent desktop backdrop surface alive across quick-hide while toggling Boxes and unboxed overlays cleanly without losing position, Z-order, or active shell styling, always restoring native `SHELLDLL_DefView` on exit, crash, or Safe Mode.
- **Crash & Recovery Safety**: `--guard` monitors `--host` at `0%` CPU, restores `StateJournal` (`HideIcons = 0` untouched, `ShowWindowAsync` restoration, autostart restoration), and triggers **Safe Mode** after `3` crashes within `300s`. Logs rotate across `5 x 2 MiB` files (`deskr.log`) alongside minidumps and PII-scrubbed diagnostic reports.

---

## 6. Rendering & Two-Tier Icon Cache (`ADR-0002`, `ADR-0003`, `ADR-0007`)

- **Renderer (`crates/render-d2d/`)**: `ID3D11Device` -> `ID2D1Device` -> `IDCompositionDesktopDevice` -> `IDCompositionVirtualSurface`. Multi-box updates use deferred recording (`render_frame_deferred`) followed by a single `commit_batch` per frame (`<= 2 ms` CPU @ 144 Hz). Automatic device-loss `bitmap_epoch` invalidation and `LayeredDibSurface` / WARP fallbacks.
- **Two-Tier `IconCache` (`crates/features/src/icon_cache.rs`, `icon_viewport.rs`, `icon_worker.rs`)**:
  - **CPU Tier**: `512` entries / `8 MiB` O(1) LRU storing premultiplied BGRA icons.
  - **GPU Tier**: `256` `ID2D1Bitmap1` entries / `4 MiB` (`ADR-0007`), keeping `1,000`-item boxes well under the `30 MB` PWS budget.
  - **Viewport-Lazy Extraction**: `IconWorkerPool` extracts visible icons off-thread (`IShellItemImageFactory` with `E_PENDING` STA retry), retains in-flight keys until `drain_completed` pops results, and caps per-frame GPU uploads to `450 us`.

---

## 7. ADR Index & Forward Roadmap

| ADR / Milestone | Topic | Status |
|---|---|---|
| `ADR-0001` | S1 Desktop-Layer Window, R3 Icon Restoration & R4 Isolation | Active (`Phase 0`) |
| `ADR-0002` | S2 Renderer Selection (D2D/DWrite/DComp) | Active (`Phase 0`) |
| `ADR-0003` | S3 Shell Icon Pipeline & Bidirectional OLE D&D | Active (`Phase 0`) |
| `ADR-0004` | S6 Honest Release `perf-gate` Harness | Active (`Phase 0`) |
| `ADR-0005` | Embedded `redb` Store (`deskr.redb`) vs SQLite | Active (`Phase 1`) |
| `ADR-0006` | SID-ACL Length-Prefixed JSON IPC Protocol | Active (`Phase 1`) |
| `ADR-0007` | 256-Entry GPU Bitmap Budget & Two-Tier `IconCache` | Active (`Phase 1`) |
| `ADR-0008` | Zero-Injection `UnboxedDesktopOverlay` | Active (`Phase 1`) |
| `ADR-0009` | Spike S4 Wallpaper Host & Depth-Matte Research Findings (Deferred Post-v1.0) | Preserved (`M2-S4-Doc`) |
| `ADR-0010` | User-Mode System Personalization Boundaries & External Mod Interoperability | Active (`Phase 2`) |
| `ADR-0011` | Opt-In Per-Application Cursor Profiles via `WINEVENT_OUTOFCONTEXT` | Active (`Phase 2`) |
| `ADR-0012` | Linux Wayland Desktop-Layer Feasibility (`zwlr_layer_shell_v1` vs GNOME `Mutter`) | Accepted (`Phase 4`) |
| **Post-v1.0 Backlog** | Island & Live Activity API, Extension System (`S5`, `plugin-api`/`plugin-host`), Video/Shader/Depth Wallpapers, Depth-Effect Clock, Global Search, Private Boxes, Smart Tabs, Deferred Widgets | Deferred Post-v1.0 |

Platform-agnostic crates (`9` crates: `deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-platform-linux`, `deskr-ipc`, `deskr-features`, `deskr-center`, `deskr-worker`) cross-check and test cleanly on `x86_64-unknown-linux-gnu`.
