# ADR-0008: Zero-Injection Unboxed Desktop Icons Surface

- **Status**: Accepted
- **Date**: 2026-11-25
- **Scope**: Phase 1 Desktop Integration (`prompt.md` §5.1, §8; `R3`, `R4`; `PROJECT.md` #10)

## Context

`deskr` supports `general.hide_desktop_icons` (default `true`) via `ADR-0001` Mechanism A (`ShowWindowAsync(SHELLDLL_DefView, SW_HIDE / SW_SHOW)` + `StateJournal` + `--guard` + startup self-heal), and exposes an optional toggle `general.unboxed_icons_stay_visible` (`prompt.md` §5.1).

During M1.3 architecture analysis, three approaches for hiding only boxed icons while keeping unboxed desktop icons visible were evaluated against R3 (zero permanent desktop mutations / 5-scenario restoration) and R4 (strict process isolation, zero Explorer injection):

1. **Per-item hiding inside `explorer.exe`'s `SysListView32` (`LVM_DELETEITEM` / `LVM_SETITEMPOSITION`)**: Requires cross-process `VirtualAllocEx` / `WriteProcessMemory` into `explorer.exe` to pass `LVITEMW` / `POINT` structs across process boundaries, breaks on desktop refresh (`F5`), and conflicts with R4's strict prohibition on cross-process tampering/injection.
2. **Mutating `FILE_ATTRIBUTE_HIDDEN` on boxed user desktop files**: Violates `prompt.md` §8 and R3 ("no user files or permanent desktop settings are lost or unintentionally modified") and leaves user files hidden if Explorer or `deskr` terminates abnormally.
3. **Zero-Injection Deskr `UnboxedDesktopOverlay` Surface**: Keep native `SHELLDLL_DefView` cleanly hidden via `ADR-0001` Mechanism A, compute `unboxed_items = (UserDesktop + PublicDesktop) \ BoxedItems` purely in `deskr-features`, and render unboxed items on a click-through `DesktopLayerWindow` (`WM_NCHITTEST` returns `HTCLIENT` on icon tile rects and `HTTRANSPARENT` everywhere else).

## Decision

We adopt **Option 3 (Zero-Injection Deskr `UnboxedDesktopOverlay` Surface)**:

1. **Pure Set Difference (`deskr-features/src/unboxed_items.rs`)**:
   - Compute `unboxed_items = (UserDesktop + PublicDesktop) \ BoxedItems` matching both rename-resilient `IconSourceKey` (`FileId`) and normalized path fallback.
   - Compute deterministic tile rectangles (`layout_unboxed_grid`) in monitor-local physical pixels.
2. **Click-Through Desktop-Layer Overlay (`deskr-platform-windows`)**:
   - When `config.general.hide_desktop_icons && config.general.unboxed_icons_stay_visible && !safe_mode` is active, `--host` maintains a `DesktopLayerWindow` owned by `desktop_root_hwnd` (`GWLP_HWNDPARENT`, `HWND_BOTTOM`, `DWMWA_EXCLUDED_FROM_PEEK`, `MA_NOACTIVATE`) with `set_passthrough_hit_rects(true, tile_rects)` so clicks outside unboxed icon tiles pass straight through (`HTTRANSPARENT`) to the desktop/wallpaper.
   - When `hide_desktop_icons == false` or `safe_mode == true`, `SHELLDLL_DefView` remains visible and the overlay is torn down.

## Consequences

- **Zero Explorer Injection (R4)**: No cross-process memory writes, subclassing, or hooks in `explorer.exe`.
- **100% R3 Restoration Guarantee**: Desktop files, attributes, and `HideIcons` registry remain untouched; `--guard`, startup self-heal, and `--restore-defaults` always restore `SHELLDLL_DefView` cleanly.
- **Linux Cross-Check Preserved**: Pure `unboxed_items` computation lives in `deskr-features` (`#![forbid(unsafe_code)]`) with zero Win32 dependencies.
