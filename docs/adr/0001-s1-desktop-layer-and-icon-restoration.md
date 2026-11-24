# ADR-0001: Spike S1 Desktop-Layer Window, R4 Hook Isolation, and R3 Desktop Icon Restoration

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 0 Spike S1 (`prompt.md` §5.1, §8, §12), R3 (Desktop Icon Restoration 5-Scenario Gate), R4 (`SetWinEventHook` Process-Isolation Boundary)

## Context

`deskr` must render desktop box surfaces above the desktop wallpaper and below all normal application windows, remain absent from the taskbar and Alt+Tab, survive `Win+D` (Show Desktop), Explorer restarts, and per-monitor DPI changes, and optionally hide native desktop icons while active without ever trapping the user or mutating user desktop files or cursor schemes (`prompt.md` §5.1, §8; `R3`, `R4`).

Live inspection and verification on Windows 11 Pro 26H2 (Build `26300.9711`, `1920x1080 @ 96 DPI`) established three key environmental facts:

1. **Windows 11 26H2 Raised `Progman` Hierarchy**: `Progman` (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW`) contains both `SHELLDLL_DefView` (`WS_EX_LAYERED`, hosting `SysListView32`) and a visible disabled child `WorkerW` wallpaper host (`WS_CHILD | WS_VISIBLE | WS_DISABLED`), while all 14 top-level `WorkerW` windows are hidden. Classic Windows 10 `0x052C` top-level `WorkerW` assumptions fail on this layout, so `deskr-platform-windows` must detect the shell hierarchy dynamically at runtime (`Win11RaisedProgman` vs `ClassicProgman` vs `Win10SplitWorkerW`).
2. **`WinSta0\Default` vs `WinSta0\exebox-*` Execution Boundary**: Automated agent/sandbox shells run on an isolated desktop (`WinSta0\exebox-*`) at Medium Integrity Level (`0x2000`, matching `explorer.exe`), whereas `Progman` and `Shell_TrayWnd` reside on `WinSta0\Default`. Because the logon session holds full desktop access on `WinSta0\Default`, attaching a clean thread via `OpenDesktopW("Default", ...)` + `SetThreadDesktop` (prior to creating windows or hooks) or launching child processes with `STARTUPINFOW.lpDesktop = "WinSta0\\Default"` crosses the desktop boundary cleanly without elevation.
3. **Process-Isolation Boundary (R4)**: `deskr` strictly forbids DLL injection or hooking `explorer.exe` (`prompt.md` §2, §14). All WinEvent observation must use `SetWinEventHook(..., WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)` only; in-context WinEvent hooks are banned across the entire repository and enforced by `cargo xtask lint-deps`.

## Decision

### 1. Desktop-Layer Attachment (`deskr-platform-windows`)

We adopt **runtime `desktop_root_hwnd` detection paired with top-level owned `WS_POPUP` windows and an unowned `ShellWatcherWindow`**:

- **Runtime Hierarchy Detection (`desktop_hierarchy.rs`)**: Locate `Progman`, inspect for direct child `SHELLDLL_DefView` + optional child `WorkerW` (`Win11RaisedProgman` / `ClassicProgman`), or fall back to enumerating top-level `WorkerW` windows hosting `SHELLDLL_DefView` (`Win10SplitWorkerW`). Never hardcode window handles or send `0x052C` blindly.
- **Box Surface Windows (`desktop_window.rs`, `desktop_surface.rs`)**: Create each surface with `WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS`, `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED` (per-pixel premultiplied ARGB via `UpdateLayeredWindow`; DComp `WS_EX_NOREDIRECTIONBITMAP` evaluated in Spike S2), owned by `desktop_root_hwnd` (`GWLP_HWNDPARENT`), and pinned to `HWND_BOTTOM` via `WM_WINDOWPOSCHANGING` whenever `SWP_NOZORDER` is unset. Under `PER_MONITOR_AWARE_V2`, top-level `WS_POPUP` windows receive `WM_DPICHANGED` natively with exact suggested rectangles.
- **Explorer Restart & R4 Hooks (`shell_watcher.rs`)**: Maintain a hidden, unowned `ShellWatcherWindow` (`WS_POPUP`, `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) that survives `explorer.exe` termination to receive `RegisterWindowMessageW("TaskbarCreated")` broadcasts and run `SetWinEventHook(..., WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)` callbacks (`EVENT_OBJECT_CREATE`/`DESTROY`, `EVENT_SYSTEM_FOREGROUND`, `EVENT_SYSTEM_MINIMIZEEND`) strictly on `deskr`'s own message loop.

**Alternatives considered and rejected/deferred**:
- *Cross-process `SetParent(box, desktop_root)` (`WS_CHILD`)*: Rejected as primary because `WS_CHILD` windows under full-virtual-screen `Progman` do not receive `WM_DPICHANGED` across mixed-DPI monitors, attach Explorer's input queue on focus, and face cross-process `WS_EX_NOREDIRECTIONBITMAP` composition constraints. Retained as a documented fallback only if Phase 1 Virtual Desktop testing reveals an OS-specific limitation.
- *Unowned `WS_POPUP` + `HWND_BOTTOM`*: Rejected because `Win+D` and desktop clicks raise `Progman` above unowned bottom-most windows.

### 2. Native Desktop Icon Visibility & R3 Restoration Architecture

We adopt **Mechanism A: Ephemeral `ShowWindowAsync(SHELLDLL_DefView, SW_HIDE / SW_SHOW)`** paired with atomic `journal.json` persistence (`deskr_core::journal::StateJournal`), zero-CPU `--guard`, startup self-heal in `--host`, and `--restore-defaults`:

- **Ephemeral Window-Level Toggle (`icon_visibility.rs`)**: Capture `DesktopIconSnapshot` (`HideIcons` registry value, `SHGetSetSettings(SSF_HIDEICONS)`, `IsWindowVisible(SHELLDLL_DefView)`, `IsWindowVisible(SysListView32)`) into `journal.json` (`clean_exit = false`) before any modification. Hide via `ShowWindowAsync(defview, SW_HIDE)`; restore via `ShowWindowAsync(defview, SW_SHOW)` and `ShowWindowAsync(listview, SW_SHOW)` only when `original_defview_visible == true` and `modified_by_deskr == true`. Because `HideIcons` in the registry is never modified, a terminated `explorer.exe` restarts with icons visible by default.
- **Message-Pumped Transition & Explorer Restart Settle**: Empirical testing on Windows 11 `26300.9711` revealed that cross-process `GWLP_HWNDPARENT` re-attachment immediately followed by `ShowWindowAsync` requires pumping the local UI message loop (`PeekMessageW` / `DispatchMessageW`) while awaiting visibility transitions, and freshly restarted `explorer.exe` requires brief settle retries (~800 ms) while shell folder initialization completes after `TaskbarCreated`.
- **Three-Layer Recovery (`journal_store.rs`, `deskr-guard`, `deskr-host`)**:
  1. *Graceful shutdown*: restores icons and atomically updates `journal.json` (`clean_exit = true`).
  2. *Forced termination (`--guard --pid <pid>`)*: waits on `OpenProcess(SYNCHRONIZE)` via `WaitForSingleObject(INFINITE)` at 0.0% CPU and restores icons immediately on abnormal/dirty host exit.
  3. *Subsequent launch & manual recovery*: `deskr --host` runs `startup_self_heal` before capturing a fresh baseline, and `deskr --restore-defaults` restores defaults directly from `journal.json`.

**Alternatives considered**:
- *Mechanism B (`HKCU\...\Explorer\Advanced\HideIcons` / `SHGetSetSettings`)*: Deferred as fallback only; mutating the persistent registry violates `prompt.md` §8 preference for self-reverting per-session changes and risks leaving icons hidden across reboots if both host and guard are killed.
- *Mechanism C (`WM_COMMAND 0x7402` toggle)*: Rejected as undocumented and non-idempotent.
- *Mechanism D ("Unboxed icons stay visible")*: Remains available as an optional user preference in Phase 1, not a forced limitation.

**Phase 1 Shipping Decision**: Based on 5/5 passing empirical R3 scenarios with zero Desktop file or registry mutations, **enabling reversible desktop-icon hiding via Mechanism A in Phase 1 is approved**.

## Measured Spike S1 + R3 Results (`WinSta0\Default`, Windows 11 Pro `26300.9711`)

Measured via `cargo run -p deskr-platform-windows --example s1_spike -- --run-all` against live `deskr.exe` (`--guard`, `--restore-defaults`, `--host`) on code commit `8a70df2` (re-verified on final HEAD):

### S1 Desktop-Layer Measurements

| Check | Measured Result | Notes |
|---|---|---|
| Thread Desktop Attachment | `exebox-*` -> `Default` | Clean-thread `OpenDesktopW("Default")` + `SetThreadDesktop` succeeded |
| Runtime Hierarchy | `Win11RaisedProgman` | `Progman` (`0x180a22`) -> `SHELLDLL_DefView` (`2425174`) + `WorkerW` (`2753324`), `SysListView32` (`7078294`) |
| Layered Window Creation | `4.84 ms` | `WS_POPUP \| WS_EX_LAYERED \| WS_EX_TOOLWINDOW \| WS_EX_NOACTIVATE`, `UpdateLayeredWindow` premultiplied ARGB |
| Z-Order Placement | `Valid` | Window index `17` < `Progman` (`18`) and > normal app (`11`) |
| Taskbar / Alt+Tab / Cloak | `Excluded`, `Not Cloaked` | `WS_EX_TOOLWINDOW`, `!WS_EX_APPWINDOW`, `DWMWA_CLOAKED == 0` |
| `Win+D` (`ToggleDesktop`) | `Survived` (`z_valid = true`) | Remained visible and pinned above `Progman` across Show Desktop toggle and restore |
| `WINEVENT_OUTOFCONTEXT` | `23` events delivered | `WINEVENT_OUTOFCONTEXT \| WINEVENT_SKIPOWNPROCESS` via `ShellWatcherWindow` |
| `WM_DPICHANGED` | `count = 1`, `dpi = 144` | Resized cleanly to OS-suggested rect and restored to `96 DPI` |

### R3 5-Scenario Restoration Matrix

| Scenario | Result | Measured Timing | Verified Invariants |
|---|---|---|---|
| 1. Normal shutdown | PASS | `39.7 ms` | `defview` hidden -> restored (`true`), `clean_exit = true`, `HideIcons = 0`, Desktop/Cursors hashes unchanged |
| 2. Forced termination (`TerminateProcess` + `deskr.exe --guard`) | PASS | `25.1 ms` (<= 2000 ms) | `deskr.exe --guard` restored `defview`/`listview = true`, `clean_exit = true`, exited `0` |
| 3. Explorer restart (3a host alive + 3b host dead) | PASS | `12385.9 ms` (`explorer` restart `2040 ms`, `pid 35472->17972`) | `TaskbarCreated = 1`, new shell started visible (`HideIcons = 0`), host re-attached, re-hid, and restored cleanly |
| 4. Guard recovery & `deskr.exe --restore-defaults` | PASS | `277.5 ms` | Both `--guard` and `--restore-defaults` restored `defview = true` and `clean_exit = true` |
| 5. Subsequent launch (`deskr.exe --host` startup self-heal) | PASS | `49.0 ms` | Healed dirty `journal.json` and restored `defview = true` before new session snapshot |

## Consequences and Caveats

- **Crate Boundaries**: Pure `StateJournal` resides in `deskr-core`; OS-agnostic traits (`DesktopHost`, `JournalStore`, `ProcessWatchdog`) reside in `deskr-platform`; all Win32/COM/`unsafe` code remains isolated to `deskr-platform-windows` with adjacent `// SAFETY:` comments and `WINEVENT_OUTOFCONTEXT` enforcement checked by `cargo xtask lint-deps`.
- **Single-Monitor 96 DPI Host**: Physical mixed-DPI multi-monitor dragging, Virtual Desktop switching (`Ctrl+Win+Left/Right`), and Windows 10 22H2 `Win10SplitWorkerW` execution were verified via runtime classification unit tests and synthetic `WM_DPICHANGED` dispatch here and remain in the Phase 1/6 manual hardware matrix (`docs/QA.md`).
