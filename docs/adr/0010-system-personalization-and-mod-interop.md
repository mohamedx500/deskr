# ADR-0010: User-Mode System Personalization Boundaries and External Mod Interoperability

- **Status**: Accepted
- **Date**: 2026-11-29
- **Scope**: Phase 2 (`M2.4`) — `prompt.md` §2, §5.7, §8, §14; `docs/PLAN.md` §3–§4

## Context

`prompt.md` §5.7 specifies two hard engineering boundaries for system personalization:
1. Implement taskbar and desktop-icon tweaks strictly through documented or well-established **per-user, standard-user** mechanisms — never replacing or hooking the OS Start menu, never injecting DLLs into `explorer.exe`, and never patching system binaries.
2. Keep binary shell mods out of the default build and document clean interoperability with external Windows customization utilities (such as Windhawk and TranslucentTB), while ensuring every OS setting touched by `deskr` is journaled before mutation and restored across clean exit, `--guard` crash recovery, startup self-heal, and `--restore-defaults`.

## Options Considered

### Option A: Standard-User Documented `HKCU` + Shell AppBar APIs Only (Selected for v1.0)
- **Taskbar alignment** (`Left` / `Center` on Windows 11): `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarAl` (`REG_DWORD` `0` or `1`) + non-blocking `SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, ..., "TraySettings", SMTO_ABORTIFHUNG, 250)`.
- **Taskbar auto-hide**: `SHAppBarMessage(ABM_GETSTATE / ABM_SETSTATE)` (`ABS_AUTOHIDE`) via `Win32_UI_Shell`.
- **Shell transparency**: `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\EnableTransparency` (`REG_DWORD` `0` or `1`).
- **Desktop icon logical size**: `HKCU\Software\Microsoft\Windows\Shell\Bags\1\Desktop\IconSize` (`REG_DWORD` `16..=128`).
- **Desktop icon visibility**: Non-destructive `SHELLDLL_DefView` visibility + `ADR-0008` `UnboxedDesktopOverlay` (already shipped in Phase 1).

### Option B: Undocumented `StuckRects3` Binary Patching or `SetWindowCompositionAttribute` Injection
- Mutating undocumented binary offsets inside `StuckRects3` requires restarting `explorer.exe` to take effect (disrupting open file copy dialogs and tray state), and calling `SetWindowCompositionAttribute` on `Shell_TrayWnd` from an external process races with DWM/Explorer updates and conflicts directly with dedicated taskbar transparency tools.

### Option C: In-Process `explorer.exe` Hooking / Start Menu Replacement
- Explicitly prohibited by `prompt.md` §2, §5.7, §14, and Owner Requirement `R4` (`WINEVENT_OUTOFCONTEXT` only; zero DLL injection; zero AV heuristic triggers).

## Decision

We adopt **Option A** exclusively in `deskr` v1.0:
1. **Opt-In Only (`personalization.enabled = false` by default)**: `deskr` never touches taskbar alignment, auto-hide, shell transparency, or desktop icon metrics unless the user explicitly enables `[themes.personalization]` or applies a `.deskrtheme` bundle that specifies personalization fields and the user has personalization enabled.
2. **Pre-Mutation Transactional Journaling**: Before mutating any value, `PersonalizationManager` captures `PersonalizationSnapshot` (`original_taskbar_al`, `original_auto_hide`, `original_transparency`, `original_icon_size`, `modified_by_deskr = true`) into `journal.json` (`.bak` LKG paired). Restoration runs automatically on clean `--host` exit, `--guard` crash recovery, startup self-heal, Control Center **Revert Theme**, and `--restore-defaults`.
3. **Zero-Conflict Interoperability with External Tools**:
   - **TranslucentTB**: Controls live XAML/DWM composition attributes on `Shell_TrayWnd` / `Shell_SecondaryTrayWnd`. Because `deskr` never calls `SetWindowCompositionAttribute` or subclasses `Shell_TrayWnd`, TranslucentTB and `deskr` run simultaneously with zero Z-order, message-loop, or DWM state contention. Users running TranslucentTB should leave `deskr`'s `taskbar_transparency` unset (`None`) so TranslucentTB owns taskbar backdrop styling.
   - **Windhawk**: Injects user-selected mods into target processes at the user's own administrative opt-in. Because `deskr` uses `OwnedPopup` desktop-layer windows (`GWLP_HWNDPARENT = desktop_root_hwnd`), `WINEVENT_OUTOFCONTEXT` hooks, and standard `IDesktopWallpaper` / `SPI_SETCURSORS` APIs, `deskr` neither interferes with Windhawk's engine nor depends on it.
   - **Post-v1.0 Extension Tier**: When the post-v1.0 extension runtime is introduced, any optional system-mod integration will remain an out-of-process, separately signed, opt-in component with one-click `--restore-defaults` rollback.

## Consequences

- **Security & Antivirus Cleanliness**: Zero process injection, zero `explorer.exe` restarts, standard-user execution (`asInvoker`), and zero SmartScreen/AV behavioral red flags.
- **Test Safety (`RSK-06`)**: `WindowsPersonalizationManager::with_test_subkey` isolates automated tests under `HKCU\Software\deskr_test_*` without touching the developer's or CI runner's live taskbar.
