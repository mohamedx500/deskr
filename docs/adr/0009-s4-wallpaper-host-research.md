# ADR-0009: Spike S4 Wallpaper Host & Depth-Matte Research Findings (Deferred Post-v1.0)

- **Status**: Accepted (Research Preserved; Production Implementation Deferred Post-v1.0)
- **Date**: 2026-11-26
- **Scope**: Pre-Phase 2 Spike S4 (`prompt.md` §5.2, §5.4; `R2`; User-Approved v1.0 Scope Revision `2026-11-26`)
- **Numbering Note**: `docs/PLAN.md` originally reserved `0008` for S4 and `0009` for S5. During Phase 1 (`M1.3`), `docs/adr/0008-unboxed-icons-surface.md` was assigned to the zero-injection unboxed icons surface, so S4 research takes `ADR-0009`.

## Context

`prompt.md` §5.2 and §5.4 originally scheduled a custom `WallpaperHostWindow` (`DirectComposition` compositing behind desktop boxes) and Depth-Effect Clock (wallpaper -> clock text -> cropped foreground subject cut-out) for Phases 2–3, gated by **Spike S4** immediately before Phase 2 (`R2`).

Before the approved v1.0 scope revision, Spike S4 (`s4_spike`) was implemented and empirically benchmarked on Windows 11 Pro 26H2 (Build `26300.9711`, `1920x1080 @ 96 DPI`, NVIDIA RTX 3060, `WinSta0\Default`) alongside headless WARP verification (`--ci`) and a full `cargo xtask perf-gate` run.

On `2026-11-26`, the project owner approved a scope refinement prioritizing a stable, low-resource v1.0:
- Keep local static wallpapers, local slideshow, day/night sets, and per-monitor wallpapers in v1.0 using the documented Windows `IDesktopWallpaper` COM API (zero resident RAM/GPU).
- Defer video wallpapers, shader/procedural wallpapers, `WallpaperHostWindow` custom cross-fades, online wallpaper providers, subject segmentation / depth matte, and Depth-Effect Clock to post-v1.0.
- Preserve all measured S4 empirical findings in `ADR-0009` before removing unused S4 scaffolding from the active v1.0 codebase.

## Evaluated Wallpaper Host Topologies (Windows 11 26H2 `Win11RaisedProgman`)

Spike S4 evaluated two zero-injection `DirectComposition` attachment candidates for `WallpaperHostWindow` (`1920x1080`) on `WinSta0\Default` (`Win11RaisedProgman` topology):

| Probe / Behavior | Candidate 1: `OwnedPopup` (`WS_POPUP`, `GWLP_HWNDPARENT = desktop_root_hwnd`, `HWND_BOTTOM`) | Candidate 2: `ChildBehindDefView` (`WS_CHILD` under `Progman`, `SetWindowPos` behind `SHELLDLL_DefView`) |
|---|---|---|
| `IDCompositionDesktopDevice::CreateTargetForHwnd` | **PASS** (`dcomp_target_ok = true`) | **PASS** (`dcomp_target_ok = true`) |
| `PrintWindow(PW_RENDERFULLCONTENT)` sky & upper digit (`12:30`) | **PASS** (`print_window_sky_ok = true`, `print_window_upper_digit_ok = true`) | **PASS** (`print_window_sky_ok = true`, `print_window_upper_digit_ok = true`) |
| `PrintWindow` occluded lower digit behind subject cut-out | **PASS** (`print_window_occluded_digit_ok = true`) | **FAIL** (`print_window_occluded_digit_ok = false` — captures foreground `SHELLDLL_DefView` icon layer when icons are visible) |
| Z-order separation | **PASS** (`box_idx < wp_idx=18 < progman_idx=19`, `app_idx=14`; boxes enforced above `wallpaper_floor_hwnd` via `WM_WINDOWPOSCHANGING`) | **PASS** within `Progman` (`defview_idx=0 < child_idx=1 < workerw_idx=2`, `total=3`) |
| Click-through (`WM_NCHITTEST` -> `HTTRANSPARENT`) | **PASS** | **PASS** |
| Non-activating (`WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`) | **PASS** | **PASS** |
| `Win+D` survival (during and after toggle) | **PASS** | **PASS** |
| Per-monitor `WM_DPICHANGED` + resize (`96 -> 144 -> 96 DPI`) | **PASS** (`dpi_resize_ok = true`) | Not received natively as `WS_CHILD` |
| `explorer.exe` restart recovery (`TaskbarCreated`) | **PASS** (`taskbar_created_count = 1`, reattaches or recreates cleanly and preserves `Boxes > WallpaperHost > Progman`) | Destroyed with parent `Progman` |

**Topology Finding**: Candidate 1 (`OwnedPopup` + `GWLP_HWNDPARENT = desktop_root_hwnd` + `DWMWA_EXCLUDED_FROM_PEEK` + `WM_WINDOWPOSCHANGING` floor Z-order pinning so Box `DesktopLayerWindow`s stay strictly above `WallpaperHostWindow`) is the validated Windows 11 26H2 host topology for post-v1.0 custom wallpaper compositing.

## Measured Release Metrics (`s4_spike` & `perf-gate`)

### 1. Live `s4_spike --all --idle-secs 5` (`WinSta0\Default`)

- **Initial 3-layer composite** (`1920x1080` wallpaper + `DepthClockSpec` text + `732x805` cropped subject cut-out): `10.325 ms`.
- **60 minute-boundary `dirty_rect` redraws** (paired `s4_spike` runs):
  - Full-suite run (`task-306`): `mean = 0.707 ms`, `p95 = 2.498 ms` (`max = 3.843 ms`, 1–2 ticks hit transient DWM scheduling variance).
  - Earlier full-suite run (`task-289`): `mean = 0.401 ms`, `p95 = 1.708 ms` (`<= 2.0 ms`), `max = 2.741 ms`.
  - Standalone `wallpaper-host` child (`pid=33644`): `mean = 0.285 ms`, `p95 = 1.062 ms` (`<= 2.0 ms`), `max = 1.245 ms`.
- **Cropped Cut-out vs Full-Frame `1920x1080` Staging**:
  - CPU/PNG staging memory: `2,357,040 B` (`732x805`) vs `8,294,400 B` (`1920x1080`) = **`71.6%` staging byte reduction**; encoded cut-out PNG `22,599 B` (`22.1 KiB`).
  - Process PWS comparison (GPU textures reside primarily in DXGI/VRAM rather than CPU PWS): `20.926 MiB` (`21,942,272 B`) cropped vs `20.957 MiB` (`21,975,040 B`) full-frame (`32,768 B` delta).
- **5-second Settled Idle (`WallpaperHostWindow` + DComp depth scene)**:
  - Private Working Set (PWS): `23,838,720 B` (**`23.84 MB` / `22.73 MiB`**, well below `30.0 MB`), Working Set `54.86 MiB`, Commit `76.26 MiB`.
  - Idle CPU: **`0.0%`**; loop wakeups: **`0`**; PDH context switches: **`0.0/s` mean / `0.0/s` steady** (`pdh_ok = true`).
  - Idle GPU utilization: **`0.0%`**; idle disk write ops: **`0`**.
- **Auto-Pause Resource Release**:
  - `destroy_bitmap` + `destroy_surface` + `set_visible(false)` verified `renderer.bitmap_count() == 0 && renderer.bitmap_bytes() == 0`; post-autopause PWS measured `22.73 MiB` (`23,838,720 B`).
- **One-Shot Worker Matte Preparation (`deskr.exe --worker --job prepare-matte:...`)**:
  - Wall time: **`84.36 ms`**; exit code `0`; worker peak WS **`29.46 MiB`** (`30,887,936 B`); host PWS before/after `1.30 MB` -> `3.65 MB`.
  - `Win32_Graphics_Imaging` WIC PNG decode/encode (premultiplied `GUID_WICPixelFormat32bppPBGRA` and `GUID_WICPixelFormat8bppGray` matte) validated with zero new crates in `Cargo.lock`, adding `+0.018 MB` to stripped `deskr.exe` (`2,591,744 B - 2,573,312 B = +18,432 B`; **`2.592 MB`**, well under `12.0 MB`).

### 2. Headless `s4_spike --ci` (WARP, `96/144/192` DPI, LTR/RTL)

- `wic_roundtrip_ok = true`, `sky_ok = true`, `upper_digit_ok = true`, `lower_digit_occluded_ok = true`, `dirty_rect_updated_ok = true`.
- `dirty_tick_mean_ms = 0.415 ms`, `dirty_tick_p95_ms = 1.001 ms` (`<= 2.0 ms`), WARP PWS `38.055 MiB` (`39,903,232 B`).
- `deskr-render-d2d` WARP golden tests validated 3-layer occlusion and `dirty_rect` partial invalidation at `96`, `144`, and `192` DPI for both LTR and Arabic RTL text layouts.

### 3. Paired `cargo xtask perf-gate` Release Verification

- `deskr.exe` stripped size: `2,591,744 B` (`2.592 MB / 2.472 MiB <= 12.0 MB`).
- `launch_probe`: `cold = 204.64 ms`, `warm_median = 204.74 ms`, `warm_max = 216.54 ms`.
- `idle_3box (5s)`: `anim_mean = 0.631 ms`, `anim_p95 = 1.142 ms`, `PWS = 23.319 MB` (`22.238 MiB`), `idle_cpu = 0.0000%`, `loop_wakeups = 0/5`, `pdh_mean = 0.000/s`, `pdh_steady = 0.000/s`, `gpu = 0.0000%`, `disk_write_ops = 0`.
- `cycles_100`: `13.957 -> 14.109 MiB` (`+0.152 MiB`), `leaked_windows = 0`.
- `box_1000`: `p95 = 1.323 ms`, `PWS = 28.508 MB` (`27.188 MiB`), `20/20` tiles, `0` blank tiles.
- Host cleanliness: `HideIcons = 0`, `0` leftover `deskr` windows, `0` `%TEMP%\deskr*` artifacts.

## Decision

1. **Preserve S4 Empirical Findings, Defer Custom Wallpaper Host & Depth Clock Post-v1.0**:
   - Adopt Windows' documented `IDesktopWallpaper` COM API for v1.0 local static wallpapers, local slideshow, day/night sets, and per-monitor wallpapers (`0` resident RAM/GPU, no `WallpaperHostWindow` surface needed in v1.0).
   - Remove the uncommitted S4 prototype code (`wallpaper_host*.rs`, `depth_matte.rs`, `image_codec.rs`, `prepare-matte` worker path, `wallpaper_floor_hwnd` hooks, `shell_restart.rs`, `depth_tests.rs`, `s4_spike/`) from the active v1.0 tree so no unused scaffolding or speculative infrastructure remains.
   - Retain `ADR-0009` as the validated architectural baseline when `WallpaperHostWindow` (`OwnedPopup` + `GWLP_HWNDPARENT`), video/shader wallpapers, or Depth-Effect Clock are revived post-v1.0.
2. **Wire WIC Decode/Encode Just-in-Time in Phase 2 (`M2`)**:
   - Revert `wic_codec*.rs` and the `Win32_Graphics_Imaging` feature from the pre-Phase 2 baseline rather than keeping unreferenced code speculatively. Phase 2 (`M2`) will add the exact `Win32_Graphics_Imaging` WIC decode/encode paths directly when box frosted-glass wallpaper pre-blur and `.deskrtheme` preview rendering consume them.
   - Keep `deskr.exe --worker` (`crates/worker`) active in v1.0 for Phase 2 SVG-to-cursor rasterization and cached wallpaper pre-blur.

## Consequences

- **Zero Dead Scaffolding in v1.0**: Active v1.0 crates remain lean, focused on Boxes, Control Center, Local Wallpapers (`IDesktopWallpaper`), Cursors, Themes, and the 4 Core Widgets (Clock, Calendar, Notes, Pomodoro).
- **De-Risked Post-v1.0 Revival**: Post-v1.0 implementation of `WallpaperHostWindow`, video/shader backgrounds, and Depth-Effect Clock does not have to rediscover Windows 11 26H2 `Win11RaisedProgman` Z-order/DComp/DPI/`Win+D`/`TaskbarCreated` behavior or `--worker` staging tradeoffs — all empirical constraints are documented here.
- **Safety & Isolation Unchanged**: All v1.0 window management remains zero-injection with `WINEVENT_OUTOFCONTEXT` only and full R3 restoration guarantees.
