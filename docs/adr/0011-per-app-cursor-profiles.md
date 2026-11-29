# ADR-0011: Opt-In Per-Application Cursor Profiles via `WINEVENT_OUTOFCONTEXT`

- **Status**: Accepted
- **Date**: 2026-11-29
- **Scope**: Phase 2 (`M2.3`) — `prompt.md` §5.6; `R4`

## Context

`prompt.md` §5.6 includes optional per-application cursor profiles (e.g., switching to a specialized cursor pack when a specific executable is active), while Requirement `R4` strictly forbids in-context WinEvent hooks, DLL injection, or hooking inside external processes.

## Decision

We implement opt-in `cursors.per_app_profiles` (`BTreeMap<String, String>` mapping lowercase executable basenames to installed cursor pack slugs) strictly out-of-process:
1. Reuse `LifecycleMonitor`'s existing `WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS` `EVENT_SYSTEM_FOREGROUND` / `EVENT_SYSTEM_MINIMIZEEND` and `EVENT_SYSTEM_DESKTOPSWITCH` hooks.
2. When `per_app_profiles` is empty (`default`) or cursors are disabled, `--host` performs **zero** foreground process queries and **zero** extra cursor syncs.
3. When non-empty, `WindowsCursorManager::foreground_process_name()` resolves the foreground window's executable basename using `GetForegroundWindow`, `GetWindowThreadProcessId`, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, and `QueryFullProcessImageNameW`. Elevated/protected processes (`ERROR_ACCESS_DENIED`) and unknown windows safely fall back (`None`) to `cursors.active_pack`.
4. `CursorEngine` keys `applied_sig` on the resolved `effective_pack` rather than raw config, avoiding redundant `HKCU\Control Panel\Cursors` writes and `SPI_SETCURSORS` broadcasts when switching between unmapped applications.

## Consequences

- **Zero Injection / Zero AV Red Flags**: Only `WINEVENT_OUTOFCONTEXT` hooks, no per-HWND subclassing, and standard-user execution.
- **Limitation**: `SPI_SETCURSORS` updates the per-user cursor scheme globally while the target application is foregrounded; UWP host containers (`ApplicationFrameHost.exe`) and protected/PPL processes fall back cleanly to `active_pack`.
