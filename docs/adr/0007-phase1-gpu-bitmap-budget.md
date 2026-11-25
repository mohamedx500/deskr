# ADR-0007: Phase 1 Active GPU Bitmap Budget & Decoupled Icon Cache

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 1 Memory & Rendering Budget (`prompt.md` §2, §5.1; `docs/reports/phase-0.md` §6.3)

## Context

In Phase 0 Spike S6 (`docs/adr/0004-s6-perf-gate-harness.md`), `box_1000` (1,000 logical items scrolled at 144 Hz) kept `512` `ID2D1Bitmap1` GPU objects and their `512` CPU pixel buffers coupled 1:1 inside `IconCache`. That yielded a Private Working Set (PWS) of `29,167,616 B` (`29.168 MB` SI / `27.816 MiB`), leaving only `0.832 MB` of headroom below the `30.000 MB` boxes-only PWS budget (`prompt.md` §2).

As Phase 1 adds real box chrome, tabs, embedded store (`deskr.redb`), and IPC handling inside `--host`, keeping 512 simultaneous `ID2D1Bitmap1` D2D/D3D11 driver resources resident would erode PWS headroom unnecessarily when a single box viewport renders only ~20 visible tiles at once.

## Decision

Decouple **GPU bitmap residency** from **CPU pixel caching** and **on-disk metadata indexing** inside `deskr_features::icon_cache::IconCache`:

1. **Tier 1 — Active GPU `ID2D1Bitmap1` Residency (`max_gpu_entries = 256`, `max_gpu_bytes = 4 MiB`)**:
   - `IconCacheConfig` adds `max_gpu_entries: usize` (`DEFAULT_GPU_BITMAP_BUDGET = 256`, matching `PerformanceConfig::gpu_bitmap_budget`) and `max_gpu_bytes: usize` (`DEFAULT_GPU_BITMAP_MAX_BYTES = 4 * 1024 * 1024`).
   - An independent GPU LRU list tracks which cached slots currently own a live GPU `BitmapId` (`ID2D1Bitmap1`).
   - `insert` stores the validated premultiplied CPU pixel buffer without forcing all 512 entries onto the GPU simultaneously (or uploads lazily on viewport `get_bitmap` / `ensure_gpu_uploaded` and enforces the GPU LRU cap independently).
   - When GPU residency reaches `max_gpu_entries` or `max_gpu_bytes`, the least-recently-used GPU bitmap is released via `renderer.destroy_bitmap(gpu_id)` while **retaining the CPU pixel buffer** in `IconCache` for zero-decode re-upload if scrolled back into view.
2. **Tier 2 — CPU Pixel Cache (`max_entries = 512`, `max_bytes = 8 MiB`)**:
   - Retains up to `512` decoded `DecodedBitmap` entries (`<= 8 MiB`) for fast scroll backfill without re-invoking `IShellItemImageFactory` on worker threads.
3. **Tier 3 — On-Disk Bounded Cache Index (`icon_cache_index` in `deskr.redb`)**:
   - `RedbStore` maintains `icon_cache_index` keyed by `(IconSourceKey, target_px, IconRequestKind)` with `content_stamp` and LRU metadata so cached disk thumbnails survive restarts cleanly within bounded storage.

## Alternatives Considered

- **Shrinking total `IconCache` to 256 entries**: Would halve CPU cache hit rate during rapid scrolling across 1,000-item boxes and violate existing `perf_budget.rs` / `s6_spike` expectations for 512-entry CPU coverage.
- **Unbounded GPU upload with `EmptyWorkingSet`**: Explicitly prohibited by `prompt.md` §7 and `ADR-0004`.

## Consequences

- `IconCache` caps live GPU `ID2D1Bitmap1` handles at `<= 256` (`<= 4 MiB`), reducing D2D/D3D11 driver backing memory in `box-1000` and Phase 1 `--host` scenes while keeping `20/20` visible viewport tiles populated at 144 Hz (`<= 2 ms` p95 frame time).
- `Config::performance.gpu_bitmap_budget` (`default = 256`, validated `32..=icon_cache_max_entries`) directly governs this GPU residency tier.
