# ADR-0002: Spike S2 Renderer Selection (Direct2D/DirectWrite + DirectComposition vs tiny-skia vs Slint)

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 0 Spike S2 (`prompt.md` §2, §4, §6, §12), R6 (`MIT OR Apache-2.0` + Arabic RTL), R7 (Linux portability of platform-agnostic crates)

## Context

`deskr` requires a resident `--host` rendering stack that meets strict desktop-layer and resource budgets (`prompt.md` §2, §4, §6):

- **Idle efficiency**: `0.0%` idle CPU, `<= 1` wakeup/s average, `0%` idle GPU.
- **Memory**: `<= 30 MB` private working set for desktop boxes only (`<= 50 MB` with widgets and island, `<= 80 MB` hard ceiling).
- **Motion**: `60–240 Hz` interruptible spring animations with `<= 2 ms` CPU time per frame.
- **Footprint & license**: `<= 12 MB` stripped `deskr.exe` single binary; dependencies compatible with `MIT OR Apache-2.0` enforced via `cargo deny check` (`deny.toml` allows `MIT`, `Apache-2.0`, `Unicode-3.0`).
- **Desktop integration & typography**: Premultiplied per-pixel alpha transparency over `Win11RaisedProgman` (`GWLP_HWNDPARENT` + `HWND_BOTTOM`, surviving `Win+D`, `TaskbarCreated`, and `WM_DPICHANGED` per ADR-0001), plus English LTR and Arabic RTL/BiDi layout mirroring (`R6`).
- **Portability (`R7`)**: Platform-agnostic crates (`deskr-core`, `deskr-anim`, `deskr-ui-kit`, `deskr-platform`, `deskr-features`, etc.) must keep `#![forbid(unsafe_code)]`, zero Win32 types, and pass `cargo check` on `x86_64-unknown-linux-gnu`.

## Options Evaluated & License Gate

1. **Option A — Direct2D + DirectWrite + DirectComposition (`deskr-render-d2d` via `windows` `0.62.2` + `windows-numerics` `0.3.1`)**:
   - **License**: `MIT OR Apache-2.0` (already locked in `Cargo.lock`; zero new third-party crates).
   - **Architecture**: Single shared `ID3D11Device` (with `D3D_DRIVER_TYPE_WARP` fallback) -> `ID2D1Device` -> `IDCompositionDesktopDevice` (`DCompositionCreateDevice2`) + `IDWriteFactory`, driving per-window `IDCompositionTarget` (`CreateTargetForHwnd(hwnd, false)`) and `IDCompositionVirtualSurface` (`DXGI_FORMAT_B8G8R8A8_UNORM`, `DXGI_ALPHA_MODE_PREMULTIPLIED`) on `WS_EX_NOREDIRECTIONBITMAP` desktop-layer windows.
   - **RTL & Text**: Native DirectWrite UAX #9 BiDi, OpenType Arabic shaping/ligatures, `"ar"` locale numerals, system font fallback (`Segoe UI Variable`), `D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE` (avoiding ClearType RGB fringing on premultiplied alpha), and bounded `IDWriteTextFormat` / `IDWriteTextLayout` caching.

2. **Option B — `tiny-skia` `0.12.0` + `cosmic-text` `0.19.0` + `LayeredDibSurface` (`UpdateLayeredWindowIndirect`)**:
   - **License**: `tiny-skia` (`BSD-3-Clause`) and transitive `arrayref` (`BSD-2-Clause`) fail `deny.toml` (`MIT`/`Apache-2.0`/`Unicode-3.0`) unless a license exception is added.
   - **Evaluation method**: Benchmarked on the identical 3-box / 60-tile / 144 Hz workload on `WinSta0\Default` in an isolated ephemeral `%TEMP%` release binary (`opt-level = "s"`, `lto = "fat"`, `strip = "symbols"`, `tiny-skia`/`cosmic-text` at `opt-level = 3`), then deleted completely so `Cargo.lock` and `deny.toml` remain unpolluted.

3. **Option C — `slint` `1.19.1` (`i-slint-renderer-software`)**:
   - **License Gate (Disqualified)**: `slint 1.19.1` on crates.io carries `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. Neither `GPL-3.0-only` (copyleft) nor `LicenseRef-Slint-*` (requires attribution badge / non-OSI proprietary terms) passes `deny.toml` or `R6` (`MIT OR Apache-2.0`).
   - **Technical Fit**: `i-slint-renderer-software` is an unstabilized internal crate (`fontdue` rasterizer) lacking full out-of-the-box Arabic BiDi/contextual shaping without external/Qt backends, and Slint owns its windowing/event loop rather than exposing `GWLP_HWNDPARENT` (`Progman`) ownership + `HWND_BOTTOM` + `WS_EX_NOREDIRECTIONBITMAP` composition. Excluded before adding to `Cargo.lock`.

## Measured Release-Mode Benchmark Results (`WinSta0\Default`)

Executed in release builds (`lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`) on Windows 11 Pro 26H2 (Build `26300.9711`, `1920x1080 @ 96 DPI`, NVIDIA RTX 3060) via `cargo run --release -p deskr --example s2_spike -- --all` (isolated child processes per mode) and the ephemeral Option B probe.

**Workload**: 3 desktop-layer boxes (`420x320`, `12 px` rounded corners), 20 item tiles per box (60 tiles total), 2 tab pills per box mirrored via `deskr_ui_kit::mirror_rect`, mixed English + Arabic RTL text (`"مرحبا deskr 2026 - الصناديق الذكية"` and `"١٢:٣٠"`), 288 animated frames (`144 Hz` spring motion), followed by a 2.0 s event-driven idle window (`MsgWaitForMultipleObjectsEx`).

| Metric / Criterion | §2 / §6 Target | Baseline (3 `WS_EX_LAYERED` windows) | Option A: `deskr-render-d2d` (D2D/DWrite + DComp) | Option B: `tiny-skia` + `cosmic-text` + `LayeredDibSurface` | Option C: `Slint` (`1.19.1`) |
|---|---|---|---|---|---|
| License (`deny.toml`) | `MIT`/`Apache-2.0` | `MIT OR Apache-2.0` | `MIT OR Apache-2.0` (PASS) | `BSD-3-Clause` / `BSD-2-Clause` (FAIL without exception) | `GPL-3.0-only` / `LicenseRef-Slint-*` (FAIL) |
| Idle Private Working Set | `<= 30.0 MB` | `1.258 MB` | `16.012 MB` (PASS) | `4.527 MB` (PASS) | Disqualified |
| Total Working Set / Commit | — | `12.391 / 1.793 MB` | `49.926 / 59.043 MB` | `15.941 / 5.055 MB` | Disqualified |
| 144 Hz Frame CPU (`mean` / `p95` / `max`) | `<= 2.0 ms` | `0.007 / 0.009 / 0.021 ms` | `0.591 / 1.506 / 8.227 ms` (PASS; `max` is cold frame 0) | `5.118 / 7.956 / 11.274 ms` (FAIL: `2.5x–4x` over budget) | Disqualified |
| Idle CPU (`GetProcessTimes`) | `0.0%` | `0.000%` | `0.000%` (PASS) | `0.000%` | Disqualified |
| Idle Loop Wakeups / PDH Steady Wakeups/s | `<= 1/s` | `0` / `0.000/s` | `0` / `0.000/s` (PASS) | `0` / `0.000/s` (PASS) | Disqualified |
| Idle GPU Engine (`PDH`) | `0%` | `0.000%` | `0.000%` (PASS) | `0.000%` (PASS) | Disqualified |
| `Win11RaisedProgman` Z-Order & `Win+D` | Valid, survives `Win+D` | `z_ok=true`, `win_d=true` | `z_ok=true`, `win_d=true` (PASS) | `z_ok=true`, `win_d=true` (PASS) | Disqualified |
| Taskbar/Alt+Tab Exclusion & Cloak | Excluded, not cloaked | `ex_ok=true`, `not_cloaked=true` | `ex_ok=true`, `not_cloaked=true` (PASS) | `ex_ok=true`, `not_cloaked=true` (PASS) | Disqualified |
| Per-Pixel Alpha Rounded Corners | Transparent `(0,0,0)` outside `r=12` | Sharp rect (`ULW` test fill) | `alpha_corners=true` (`corner=(0,0,0)`, `tab=(0,120,212)`) | `alpha_corners=true` | Disqualified |
| Arabic RTL + BiDi Shaping | Native Arabic + `ar` numerals | N/A | Native DirectWrite (`218.62 DIPs` measured) | `cosmic-text` (`fontdb` + `harfrust` + `swash`) | Lacks built-in software BiDi |
| Stripped Binary Size | `<= 12.00 MiB` | `deskr.exe = 0.24 MiB` (`250,368 B`) | `s2_spike.exe = 0.31 MiB` (`322,048 B`) | `optb_probe.exe = 2.05 MiB` (`2,148,352 B`, `6.7x` Option A) | Disqualified |

## Decision

**Select Option A (`deskr-render-d2d`: Direct2D + DirectWrite + DirectComposition) as the primary renderer for `deskr`**, placed behind safe backend-agnostic traits in `deskr-ui-kit` (`#![forbid(unsafe_code)]`):

1. **Performance**: Option A satisfies the `<= 2.0 ms` per-frame CPU budget (`0.591 ms` mean / `1.506 ms` p95 across 3 simultaneously animated boxes with 60 tiles and mixed English/Arabic RTL text), whereas CPU `tiny-skia` + `cosmic-text` + `UpdateLayeredWindowIndirect` (`5.118 ms` mean / `7.956 ms` p95) misses the `2.0 ms` budget even at `96 DPI` and would degrade further (`~4x` pixel area) at `200%` DPI.
2. **Memory & Idle**: `16.012 MB` private working set sits well inside the `30 MB` boxes-only target, with `0` idle message wakeups, `0.000/s` steady-state PDH context switches, and `0.000%` idle CPU/GPU when springs settle.
3. **Compliance & Footprint**: Uses `windows` `0.62.2` and `windows-numerics` `0.3.1` already locked in `Cargo.lock` (`MIT OR Apache-2.0`), keeps `deskr.exe` at `0.24 MiB` (`s2_spike.exe` at `0.31 MiB` vs `2.05 MiB` for Option B), and passes `cargo deny check` cleanly.
4. **Control Center (`--center`)**: `--center` will share `deskr-ui-kit` + `deskr-render-d2d` to keep binary size, Fluent design tokens, and Arabic RTL behavior unified without embedding a second GUI toolkit (`prompt.md` §4).

## Consequences & Implementation Rules

- **Safe Trait Boundary (`deskr-ui-kit`, `deskr-platform`)**:
  - `deskr-ui-kit` (`#![forbid(unsafe_code)]`, zero Win32 types) owns `Geometry` (`mirror_rect` for LTR/RTL), `DesignTokens`, `TextRequest` / `TextMetrics` / `TextMeasurer`, `FrameScene` / `DrawOp`, and `RendererBackend` / `BoxSurfaceRenderer`.
  - `deskr-platform` (`#![forbid(unsafe_code)]`) defines `SurfacePresentationMode` (`LayeredBitmap` vs `DirectComposition`) and `ProcessMetricsSnapshot`.
  - `deskr-render-d2d` gates `windows`/`windows-numerics` under `[target.'cfg(windows)'.dependencies]` and `#[cfg(windows)]`, keeping all 9 platform-agnostic workspace crates green on `x86_64-unknown-linux-gnu` (`R7`) and allowing future software/cross-platform `render-*` crates post-v1.0.
- **DirectComposition Window Rules (`deskr-platform-windows`)**:
  - `DesktopLayerWindow` supports `SurfacePresentationMode::DirectComposition` (`WS_EX_NOREDIRECTIONBITMAP` without `WS_EX_LAYERED`), suppresses GDI background erasures (`WM_ERASEBKGND -> LRESULT(1)`), validates `WM_PAINT` (`ValidateRect`), and handles `WM_NCHITTEST` (`HTTRANSPARENT` outside rounded corner radii because `WS_EX_NOREDIRECTIONBITMAP` does not auto-pass-through `alpha == 0` pixels like `WS_EX_LAYERED`).
  - `LayeredDibSurface` (`CreateDIBSection` + `UpdateLayeredWindowIndirect` with `prcDirty`) remains available in `deskr-platform-windows` as a lightweight layered helper/fallback.
- **Direct2D / DirectComposition SDK Invariants (`deskr-render-d2d`)**:
  - `IDCompositionSurface::BeginDraw` already opens the surface draw session; callers must never invoke `ID2D1DeviceContext::BeginDraw`/`EndDraw`, only `surface.EndDraw()` followed by `dcomp_device.Commit()`.
  - Apply `updateOffset - dirtyOrigin` (converted from physical pixels to DIPs via `96.0 / dpi`) when calling `SetTransform`, and always use `D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE` for crisp alpha-blended text.
  - Handle `D2DERR_RECREATE_TARGET` / `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET` by recreating `D2dSharedDevice` and active surfaces cleanly, with `D3D_DRIVER_TYPE_WARP` fallback.

## Caveats

- **Single-GPU / Single-DPI Host**: Measured on `1920x1080 @ 96 DPI` with an NVIDIA RTX 3060. Integrated GPUs (Intel UHD / AMD Radeon iGPU) and physical `125% / 150% / 200%` multi-DPI monitor dragging remain in the Phase 1/6 hardware QA matrix (`docs/QA.md`); GPU-accelerated D2D/DComp is expected to preserve the `<= 2 ms` CPU frame budget across high-DPI scaling far better than CPU rasterization.
- **Cold Frame 0 Warmup**: First-frame shader/glyph-atlas warmup (`8.227 ms`) occurs once at surface initialization; steady-state 144 Hz animation frames stay below `2.0 ms` (`0.591 ms` mean / `1.506 ms` p95).
- **Hook Isolation Reminder**: All shell observation remains strictly out-of-context (`WINEVENT_OUTOFCONTEXT`); in-context hooks remain forbidden across the repository.
