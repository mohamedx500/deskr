# ADR-0003: Spike S3 Shell Icon/Thumbnail Pipeline, Bounded LRU Cache, DPI Scaling & Explorer OLE Drag-and-Drop

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 0 Spike S3 (`prompt.md` §2, §5.1, §8, §12; `R1`, `R4`, `R6`, `R7`)

## Context

`deskr` desktop boxes must display crisp native Windows file, folder, `.lnk`, `.url`, `.exe`, and image/document thumbnails across mixed-DPI monitors (`100%`–`200%+`) and support bidirectional Explorer drag-and-drop (`Explorer -> deskr` and `deskr -> Explorer`, including drop-on-executable-tile) while honoring strict Phase 0 invariants:

- **Resource budgets (`prompt.md` §2)**: `<= 30 MB` private working set for boxes-only mode, `<= 2.0 ms` per animated 144 Hz UI frame (`mean`/`p95`), `0.0%` idle CPU, `0` idle message wakeups, and `0.0%` idle GPU utilization.
- **Safety & crate isolation**: `#![forbid(unsafe_code)]` and zero Win32 types outside `deskr-platform-windows` and `deskr-render-*`; every `unsafe` block backed by an adjacent `// SAFETY:` comment; strictly `WINEVENT_OUTOFCONTEXT` with zero in-context hooks or DLLs injected into `explorer.exe` (`R4`).
- **License & lockfile stability**: Zero new third-party dependencies outside `Cargo.lock` (`MIT OR Apache-2.0` / `Unicode-3.0` enforced by `cargo deny check`); all platform-agnostic crates remain `cargo check`-clean on `x86_64-unknown-linux-gnu` (`R7`).
- **Desktop-layer interop (`ADR-0001`, `ADR-0002`)**: `DesktopLayerWindow` runs in `DirectComposition` mode (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`) owned by `Progman` on `WinSta0\Default`.

## Decision

### 1. Platform-Agnostic Traits (`deskr-platform`, `deskr-ui-kit`)

- **`deskr-platform::icons` (`#![forbid(unsafe_code)]`)**:
  - `IconSourceKey` models rename-resilient NTFS/ReFS `FileId { volume_serial: u64, file_id: u128 }` alongside `Path(String)` fallback for virtual shell items, FAT32, or missing paths.
  - `IconProvider` (`Send + Sync`) exposes `resolve_source_key(&Path)` and `extract_icon(&IconRequest) -> Result<DecodedBitmap, PlatformError>`, guaranteeing premultiplied BGRA8 output (`b <= a && g <= a && r <= a`).
- **`deskr-platform::drag_drop` (`#![forbid(unsafe_code)]`)**:
  - Defines `DropEffect`, `DropEffectMask`, `DragModifiers`, `DragPayload`, `DropTargetHit`, `DropFeedback`, `DragDropEvent`, `DragOutOutcome`, `DropTargetHandler`, and `DragDropHost`.
  - Pure helper `negotiate_drop_effect(allowed, modifiers, hit)` implements Explorer modifier precedence (`Ctrl+Shift`/`Alt -> Link`, `Ctrl -> Copy`, `Shift -> Move`) while **enforcing that `DropEffect::Move` is NEVER returned for `DropTargetHit::ExecutableTile` or virtual-box `DropTargetHit::BoxInsertion { is_virtual_box: true, .. }`** even when `Shift` is held.
- **`deskr-platform-linux`**: Implements `IconProvider` and `DragDropHost` stubs returning `PlatformError::Unsupported(...)`.
- **`deskr-ui-kit::backend`**: Extends `RendererBackend` with `upload_bitmap(BitmapUpload<'_>) -> Result<BitmapId, UiError>`, `destroy_bitmap(BitmapId)`, `bitmap_epoch() -> u64`, and batched multi-surface composition (`render_frame_deferred` + `commit_batch`), validating positive dimensions, finite positive DPI, `stride >= width * 4`, `pixels.len() >= stride * height`, and `DrawOp::DrawBitmap` finite/non-negative destination bounds and opacity in `0.0..=1.0`.

### 2. Direct2D `BitmapStore`, Batched DComp Commit & `DrawOp::DrawBitmap` (`deskr-render-d2d`)

- **`D2dSharedDevice::upload_dc`**: Retains a persistent `ID2D1DeviceContext` created from `ID2D1Device` so icon worker completions can upload `ID2D1Bitmap1` (`D2D1_BITMAP_OPTIONS_NONE`, `DXGI_FORMAT_B8G8R8A8_UNORM`, `D2D1_ALPHA_MODE_PREMULTIPLIED`) outside `IDCompositionVirtualSurface::BeginDraw` brackets.
- **Single-Commit DirectComposition Batching**: `D2dRenderer::render_frame_deferred` records D2D surface draws across all updated desktop boxes (`BeginDraw` / `EndDraw`) and sets `pending_commit`, while `D2dRenderer::commit_batch` invokes `IDCompositionDesktopDevice::Commit()` **once per frame** (with device-loss recovery in `surface_retry.rs`). This eliminates per-surface `DComp::Commit()` contention when multiple boxes animate simultaneously at 144 Hz.
- **`BitmapStore` (`crates/render-d2d/src/bitmap.rs`)**: Tracks `BitmapId -> ID2D1Bitmap1` and total GPU byte footprint. On `D2DERR_RECREATE_TARGET` / `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET`, `rebuild_surfaces()` clears stale COM bitmaps and increments `epoch`, causing `IconCache::get_bitmap` to re-upload retained CPU pixel buffers lazily.
- **`DrawOp::DrawBitmap`**: Renders via `ID2D1DeviceContext::DrawBitmap`, selecting `D2D1_INTERPOLATION_MODE_LINEAR` when physical destination size matches `bitmap.GetPixelSize()` within `0.5 px` and `D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC` when scaled.

### 3. Shell Extraction & Premultiplied BGRA Normalization (`deskr-platform-windows::icon_extract`)

- **STA COM Guard**: Worker threads and synchronous probes initialize `CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)` via RAII `ComApartmentGuard`.
- **Two-Stage `IShellItemImageFactory::GetImage`**:
  1. Stage 1 (`IconOrThumbnail` / `ThumbnailOnly`): `SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT` (+ optional `SIIGBF_CROPTOSQUARE`) extracts WIC/Shell thumbnails for images and documents.
  2. Stage 2 fallback (`IconOnly` or Stage 1 failure): `SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT | SIIGBF_SCALEUP`.
  - **`SIIGBF_BIGGERSIZEOK` is avoided** so Windows does not return oversized `256x256` (`256 KiB`) bitmaps for `48x48` (`9 KiB`) requests.
- **`GetDIBits` & 3-Case Alpha Normalization**:
  - Wraps `HBITMAP` in `OwnedHbitmap` (`DeleteObject`), reads `BITMAP` dimensions, and extracts top-down 32bpp `BI_RGB` pixels (`biHeight = -h`) via `GetDIBits` without selecting the bitmap into the screen-compatible `HDC`.
  - Normalizes all Windows handler outputs into valid premultiplied BGRA8:
    1. *All-zero alpha on non-black image*: sets `alpha = 255`.
    2. *Straight / non-premultiplied alpha (`b > a || g > a || r > a`)*: premultiplies `(c * a) / 255`.
    3. *Valid PARGB*: zero-copy passthrough.

### 4. Bounded O(1) LRU Cache, DPI Scaling & STA Worker Pool (`deskr-features`)

- **DPI Bucket Quantization**: `quantize_icon_px(logical_dip, dpi)` rounds `logical_dip * (dpi / 96.0)` up to `[16, 20, 24, 32, 40, 48, 64, 72, 96, 128, 256]`, mapping `32 DIP` @ `96/144/192 DPI` to `32/48/64 px` and `48 DIP` @ `192 DPI` to `96 px`.
- **Bounded O(1) LRU (`IconCache`)**: Intrusive doubly-linked slot list + `HashMap<IconCacheKey, usize>` bounded by **`max_bytes = 8 MiB`** and **`max_entries = 512`**. Every eviction calls `renderer.destroy_bitmap(evicted_id)` in lockstep.
- **Non-Blocking `IconWorkerPool` & Frame-Budgeted Upload/Dirty-Redraw Scheduling**:
  - Bounded `mpsc::sync_channel` worker pool with `HashSet<IconCacheKey>` in-flight deduplication and optional UI wakeup callback so cold shell extraction never runs on the UI thread.
  - Per-frame upload budgeting drains 1 completed icon (`pool.drain_completed(1)`) on the 144 Hz (`6.94 ms`) loop and uploads at most 1 additional icon only while frame elapsed time remains `< 450 us`, spreading GPU uploads evenly without spiking frame budgets.
  - Per-box dirty-region tracking (`BoxDirty::Clean | Rect(Rect) | Full`) redraws only surfaces whose tiles were newly uploaded (unioning tile bounds into `FrameScene::dirty_rect`) plus the active animated tile at 144 Hz, skipping clean boxes and issuing a single `D2dRenderer::commit_batch()` per frame.
  - Frame and cold-extraction `p95` percentiles use standard nearest-rank indexing: `(len * 95).div_ceil(100).saturating_sub(1).min(len - 1)` (`136` for `N=144`, `56` for `N=60`).

### 5. OLE Drag-and-Drop & `WS_EX_NOREDIRECTIONBITMAP` Interop (`deskr-platform-windows::ole_*`)

- **OLE STA Threading (`OleStaGuard`)**: UI thread initializes OLE via `OleInitialize(None)` / `OleUninitialize()`. Existing `CoInitializeEx(COINIT_APARTMENTTHREADED)` calls (e.g., `toggle_desktop_win_d`) nest cleanly (`S_FALSE`).
- **Private `#[implement(...)]` COM Wrappers**: Declares `windows-core = "0.62"` (already locked in `Cargo.lock`) directly under `[target.'cfg(windows)'.dependencies]` in `deskr-platform-windows/Cargo.toml` for `#[implement]` macro expansion, keeping all `#[implement]` structs module-private to satisfy `missing_docs = "warn"`:
  - `IDropTarget` (`DeskrDropTarget`): extracts `CF_HDROP` via RAII `StgMediumGuard` (`ReleaseStgMedium`) and `HDROP(medium.u.hGlobal.0)` -> `DragQueryFileW`, converts screen `POINTL` to local DIPs via `ScreenToClient` + `GetDpiForWindow`, best-effort forwards to `CLSID_DragDropHelper` (`IDropTargetHelper`), and invokes safe `DropTargetHandler`.
  - `IDataObject` + `IEnumFORMATETC` (`FileDropDataObject` / `FormatEtcEnum`): serves `CF_HDROP` (`DROPFILES` with `fWide = TRUE`, double-null UTF-16) and `CFSTR_PREFERREDDROPEFFECT` (`SetData` also retained for `IDragSourceHelper`), supporting multi-folder box selections (`SHCreateDataObject` is avoided as primary because it requires a single parent PIDL).
  - `IDropSource` (`DeskrDropSource`): handles `QueryContinueDrag` / `GiveFeedback` (`DRAGDROP_S_USEDEFAULTCURSORS`).
- **`WS_EX_NOREDIRECTIONBITMAP` Hit-Testing & `WM_DESTROY` Revocation**:
  - `WM_NCHITTEST` returns `HTCLIENT` inside the rounded rect (routing OLE `WindowFromPoint` drags to `RegisterDragDrop`) and `HTTRANSPARENT` outside rounded corners (falling through to `Progman` / `SHELLDLL_DefView`), while `WS_EX_NOACTIVATE` preserves Explorer foreground focus.
  - Because `WM_CLOSE` synchronously invokes `DestroyWindow(hwnd)` before Rust `Drop`, `WindowState::drag_drop_registered` invokes `RevokeDragDrop(hwnd)` directly inside `WM_DESTROY` (`desktop_window.rs`) as well as in `OleDropTargetGuard::drop` when `IsWindow(hwnd)` holds.

## Measured Release-Mode Benchmark & Interop Results (`WinSta0\Default`)

Measured in `--release` (`lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`) on Windows 11 Pro 26H2 (Build `26300.9711`, `1920x1080 @ 96 DPI`, NVIDIA RTX 3060) via `cargo run --release -p deskr --example s3_spike --locked` against an isolated `%TEMP%` 60-item corpus (`.exe`, `.lnk`, `.url`, folders, `.txt`/`.json`, `.png`/`.bmp`, Unicode `"مرحبا.txt"`):

### Icon Pipeline, LRU, DPI & `DrawBitmap` Metrics

| Metric / Verification | Target / Gate | Measured Result | Status |
|---|---|---|---|
| 60-Item Type & Premul BGRA Matrix | `width > 0`, `max_alpha > 0`, `r,g,b <= a` | `items=60`, `premul_ok=true`, `thumbs_ok=true` | PASS |
| `FileId` Persistence Across Rename | `IconSourceKey::FileId` equal before/after | `rename_ok=true` | PASS |
| DPI Scaling Buckets | `32@96/144/192 -> 32/48/64`, `48@192 -> 96` | `dpi_ok=true` (`32, 48, 64, 96 px`) | PASS |
| Bounded LRU Eviction (`120 -> 64` cap) | `cache.len() <= 64`, `bitmap_count() <= 64` | `evict_ok=true` (`>= 56` lockstep evictions) | PASS |
| Cold 60-Item Sync Extraction | Measured baseline (`mean / p95 / max`) | `8.405–9.437 / 22.444–27.710 / 83.803–106.016 ms` | Measured |
| Warm LRU Lookup (`60` hits) | O(1) lookup | `0.06–0.07 us / item` | PASS |
| Async 144 Hz UI Frame Time (frame-budgeted upload, dirty-rect redraw, batched commit) | `mean / p95 <= 2.0 ms` | `0.398–0.453 / 0.810–1.107 ms` (`max = 2.873–4.497 ms`) across 5 consecutive runs | PASS |
| Live `DirectComposition` `DrawBitmap` | Non-bg pixels across all 3 boxes via `PrintWindow` | `draw_bitmap_ok=true` | PASS |
| Private Working Set (3 DComp boxes + 60 icons) | `<= 30.0 MB` | `20.539–21.195 MB` (`WS=71.164–75.117`, `Commit=65.461–67.613 MB`) | PASS |
| Idle CPU / Wakeups / PDH GPU | `<= 0.05%` CPU, `<= 5` wakeups (`<= 1.0/s`), `<= 0.05%` GPU | `0.000%` CPU, `0` wakeups (`0.000/s` PDH steady), `0.000%` GPU across 5 runs | PASS |

### OLE Drag-and-Drop (`Explorer <-> deskr`) & Zero-Leak Matrix

| Check | Scope / Invariant | Measured Result | Status |
|---|---|---|---|
| `RegisterDragDrop` + `WM_NCHITTEST` | `WS_EX_NOREDIRECTIONBITMAP \| WS_EX_NOACTIVATE` | `nchittest_ok=true` (`HTCLIENT` inside, `HTTRANSPARENT` corner) | PASS |
| `Explorer -> deskr` `IDropTarget` + `CF_HDROP` | ASCII + `"مرحبا.txt"` across `Ctrl`/`Shift`/`Alt`, `DragLeave` | `roundtrip_ok=true`, `leave_ok=true` | PASS |
| Safe `DROPEFFECT` on Executable Tile (`Shift`) | Must NEVER emit `DROPEFFECT_MOVE` | `exe_tile_safe=true` (`Copy`) | PASS |
| `deskr -> Explorer` Real Shell `IDropTarget` | `IShellFolder::CreateViewObject::<IDropTarget>` | `shell_ok=true` (`Copy`) | PASS |
| Modal `DoDragDrop` Cancel & Idle CPU | `DRAGDROP_S_CANCEL`, `<= 0.05%` idle CPU afterward | `cancel_ok=true`, `0.000%` CPU across 5 runs, `0` wakeups (`0.000/s` PDH), `0.000%` GPU | PASS |
| COM Refcounts, Windows & Temp Cleanup | `AtomicUsize == 0`, `leftover == 0` | `com_zero=true`, `leftover_deskr_windows=0`, `leftover_temp_dirs=0` | PASS |

## Consequences and Caveats

- **Crate Boundaries**: `IconProvider` and `DragDropHost` live in `deskr-platform` (`#![forbid(unsafe_code)]`), `BitmapUpload` / `RendererBackend` extensions live in `deskr-ui-kit` (`#![forbid(unsafe_code)]`), `IconCache` / `IconWorkerPool` live in `deskr-features` (`#![forbid(unsafe_code)]`), and all Win32/COM/`#[implement]` code stays isolated inside `deskr-platform-windows` and `deskr-render-d2d`.
- **Single-DPI Host & Live Mouse Drag**: `96/144/192 DPI` bucket rendering and `WM_NCHITTEST` routing were verified programmatically on Windows 11 `26300.9711` (`1920x1080 @ 96 DPI`); interactive multi-monitor mixed-DPI dragging and Phase 1 on-disk LRU cache persistence (`sqlite`/KV store ADR) remain scheduled for Phase 1/6 QA.
- **Process-Isolation Boundary (`R4`)**: Zero hooks or callbacks are loaded into `explorer.exe`; all OLE drag-and-drop runs through standard documented out-of-process COM interfaces on `deskr`'s UI STA thread, and `cargo xtask lint-deps` continues to forbid in-context WinEvent hooks across all source and documentation files.
