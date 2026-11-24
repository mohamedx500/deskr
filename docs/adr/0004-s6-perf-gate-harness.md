# ADR-0004: Spike S6 Honest Release `perf-gate` Harness

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 0 Spike S6 (`prompt.md` §2, §7, §12; `R1`, `R7`)

## Context

`deskr` enforces strict resource and latency budgets in release builds (`prompt.md` §2, §7):

- **Core executable**: `<= 12 MB` stripped (`deskr.exe`).
- **Launch latency**: first box visible `<= 500 ms` warm, `<= 1 s` cold.
- **Idle CPU & wakeups**: `0.0%` (`<= 0.05%` threshold), `<= 1` wakeup/s average, zero polling loops, zero `timeBeginPeriod` calls.
- **Idle GPU**: `0%` (`<= 0.05%` PDH `\GPU Engine` threshold).
- **Private working set (PWS)**: `<= 30 MB` target for boxes-only (`<= 50 MB` with widgets and island in Phases 3–4, `<= 80 MB` hard ceiling).
- **Animation frame CPU**: `<= 2.0 ms` per frame (`p95`) across 60–240 Hz motion.
- **Idle disk I/O**: `0` idle disk write operations outside debounced atomic saves.
- **Measurement honesty (`prompt.md` §7)**: report genuine private working set, commit, CPU time, wakeups/s, GPU utilization, and disk writes without `EmptyWorkingSet`, `SetProcessWorkingSetSize`, or synthetic working-set trimming.

Designing `cargo xtask perf-gate` for both local Windows hosts and GitHub Actions CI introduces four structural constraints:

1. **`xtask` Win32 Isolation (`cargo xtask lint-deps`)**: `xtask` is enforced as `#![forbid(unsafe_code)]` with zero workspace crate dependencies and zero Win32 crates (`windows`, `windows-sys`, `windows-core`).
2. **Phase 0 `deskr.exe --host` Stub**: In Phase 0, `deskr.exe --host` runs `startup_self_heal`, constructs lazy `D2dRenderer::default()`, logs, and exits immediately without creating desktop-layer windows or pumping a 3-box DComp scene. Measuring `deskr.exe --host` alone would omit real D3D11/D2D/DWrite/DComp initialization and box rendering costs.
3. **Standard-User Cold Launch Constraint**: Purging Windows' kernel Standby File Cache requires Administrator privileges (`NtSetSystemInformation` / `SeProfileSingleProcessPrivilege`), violating `prompt.md` §2 ("standard-user operation, never needs admin"). Copying binaries to temp locations writes pages into the NTFS file cache rather than clearing it.
4. **Headless GitHub Actions CI (`windows-latest`)**: CI runners lack an interactive `WinSta0\Default` `Progman` desktop session and hardware GPU (`D3D11` falls back to software WARP on shared vCPUs). Running live `WinSta0\Default` + hardware PDH GPU checks in `--ci` would either fail spuriously or report misleading WARP frame timings.

## Decision

### 1. Two-Tier Harness Architecture (`xtask` + Isolated `s6_spike` Child Runner)

We separate pure-Rust orchestration and budget validation from Win32/D2D/PDH workload execution:

- **Pure-Rust Gate (`xtask/src/perf_gate.rs`, `perf_budget.rs`, `perf_report.rs`)**:
  - Builds `--release -p deskr --locked` and `--release -p deskr --example s6_spike --locked` (`opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`, `strip = "symbols"`, with `opt-level = 3` for `core`, `anim`, `ui-kit`, and `render-d2d`).
  - Verifies stripped `deskr.exe <= 12_000_000` bytes (`12.00 MB` SI / `11.44 MiB`, satisfying both `12.00 MB` and `12.00 MiB`).
  - Probes `deskr.exe --version`, `--help`, and `--host` (4 runs: Run 1 cold, Runs 2..4 median warm) with `DESKR_JOURNAL_PATH` pointed at an isolated RAII temp directory so `%LOCALAPPDATA%\deskr` and Desktop state remain untouched.
  - Executes `s6_spike.exe` (`--ci` or live `--all --idle-secs <N>`), parses `S6_REPORT_JSON=...`, and validates all metrics via unit-tested `perf_budget::validate_report` (rejecting `NaN`, `inf`, negative values, `ci_mode` mismatches, `idle_secs < 1`, `cycles < 100`, empty or mismatched `warm_launch_samples_ms`, `pdh_ok == false`, `pdh_wakeups_mean_per_sec > 1.0`, `box_1000` `min_rendered_tiles != 20` / `total_blank_tiles != 0` / `cache_evictions == 0`, `pws_bytes` vs `MB`/`MiB` unit drift, `ci_micro` bounds violations, leftover `Deskr*` windows, leftover temp directories, and any budget regression).
- **Isolated Multi-Mode Workload Binary (`crates/app/examples/s6_spike/`)**:
  - Uses `#![forbid(unsafe_code)]`, calling safe wrappers in `deskr-platform-windows` (`process_metrics.rs` and new `process_io.rs`) and `deskr-render-d2d`.
  - **`--mode launch-probe`**: Attaches `WinSta0\Default`, detects `Progman`, creates 3 `DesktopLayerWindow` (`DirectComposition`) surfaces, initializes `D2dRenderer::new()`, renders frame 0, calls `commit_batch()`, and prints `S6_FIRST_BOX_VISIBLE`. Parent runs 4 isolated child spawns: Run 1 post-build is recorded as `cold_launch_ms` (`<= 1000.0 ms`); Runs 2..4 are recorded as `warm_launch_samples_ms` (`warm_launch_median_ms` and `warm_launch_max_ms <= 500.0 ms`).
  - **`--mode idle-3box --idle-secs <N>`** (default `5 s`, `--soak` = `600 s`): Creates 3 `DesktopLayerWindow` (`DirectComposition`) surfaces with 60 real shell icons (`IconWorkerPool` + `IconCache` in isolated `%TEMP%\deskr_s6_spike_<pid>`), executes 288 animated frames at 144 Hz (`6.944 ms` pacing) with English LTR + Arabic RTL headers (`DrawBitmap` + single `commit_batch()`), verifies non-background icon pixels inside tiles `[0, 5, 19]` against both `surface_bg` and tile `card_bg` via `PrintWindow` across all 3 boxes, settles for `1.0 s`, emits `IDLE_START pid=<pid> tid=<tid>`, and runs an event-driven `MsgWaitForMultipleObjectsEx` idle window. Parent attaches `GpuEngineMonitor::for_pid` and `ThreadWakeupMonitor::for_thread("s6_spike", tid)` externally, propagating any PDH initialization/collection error (`pdh_ok == true` required) rather than falling back to `0.0`.
  - **`--mode cycles-100`**: Executes 100 create/render/commit/destroy cycles of `DesktopLayerWindow` + `D2dRenderer` surfaces, checking `pws_after_100 - pws_after_10 <= 2.0 MiB` and `leaked_windows == 0`.
  - **`--mode box-1000`**: Populates 1,000 logical `ItemId` records, seeds `IconCache` (`max_entries = 512`, `max_bytes = 8 MiB`) with `0..512`, and scrolls a 20-tile viewport (`492..655`) across 144 frames at 144 Hz under the `ADR-0003` upload budget while asserting genuine LRU eviction (`evictions > 0`) and `20/20` rendered tiles (`min_rendered_tiles == 20`, `total_blank_tiles == 0`, `frame_p95_ms <= 2.0 ms`, `pws <= 30.0 MB`).
  - **`--ci`**: Runs CPU-side 1,000-item `FrameScene`/`SpringState`/`IconCache` (`NoopRenderer`, 144 frames) plus a `D2dRenderer::new_warp()` single-surface smoke render, while reporting `SKIPPED (--ci)` explicitly for live `WinSta0\Default` and PDH GPU checks.

### 2. Honest OS Metrics & Concurrent `E_PENDING` Shell Fix

- **Metrics sampled without trimming**:
  - `WorkingSetSize` and `PrivateUsage` (Commit) via `GetProcessMemoryInfo` (`PROCESS_MEMORY_COUNTERS_EX`).
  - Private Working Set (`PWS`) via `QueryWorkingSet` counting pages without the shared flag (`(flags & 0x100) == 0`), reported in exact bytes, SI `MB` (`<= 30.0 MB` = `30_000_000` bytes), and IEC `MiB`.
  - CPU utilization via `GetProcessTimes` (`kernel + user` 100 ns delta normalized across logical cores).
  - Disk write I/O via `deskr_platform_windows::process_io::sample_current_process_io` (`GetProcessIoCounters` -> `WriteOperationCount`, `WriteTransferCount`), enforcing `0` write ops during idle.
  - Loop wakeups via `MsgWaitForMultipleObjectsEx` (`WAIT_OBJECT_0` count) plus OS thread context switches/sec via PDH `\Thread(s6_spike/*)\Context Switches/sec` (enforcing both `pdh_mean <= 1.0/s` and `pdh_steady <= 1.0/s`).
  - GPU utilization via PDH `\GPU Engine(pid_<pid>_*)\Utilization Percentage` (`<= 0.05%`).
  - Frame `p95` via nearest-rank indexing: `((len * 95).div_ceil(100)).saturating_sub(1).min(len - 1)`.
- **Shell `E_PENDING` (`0x8000000A`) Fix (`icon_extract.rs`)**: Running 2 concurrent `IconWorkerPool` STA threads against freshly generated `%TEMP%` files exposed `IShellItemImageFactory::GetImage` returning `E_PENDING` (`0x8000000A`). `get_image` now pumps pending STA messages and retries up to 15 times (`10 ms` step) on `E_PENDING`, eliminating transient worker extraction failures cleanly.

## Measured Release Results (`WinSta0\Default`, Windows 11 Pro `26300.9711`)

Measured in `--release` on Windows 11 Pro 26H2 (Build `26300.9711`, `1920x1080 @ 96 DPI`, NVIDIA RTX 3060) immediately following final Phase 0 code edits:

### Live Mode (`cargo xtask perf-gate`, `idle_secs = 5`)

| Check / Metric | §2 / §7 Budget | Measured Result | Status |
|---|---|---|---|
| Stripped `deskr.exe` size | `<= 12.000 MB` (`<= 11.444 MiB`) | `250,880 B` (`0.251 MB` / `0.239 MiB`) | PASS |
| `deskr.exe --host` stub (`cold` / `warm_median`) | `<= 1000.0` / `<= 500.0 ms` | `11.25 ms` / `9.12 ms` | PASS |
| `launch_probe` 3 DComp boxes (`cold` / `warm_median` / `warm_max`) | `<= 1000.0` / `<= 500.0 ms` | `203.54 ms` / `185.95 ms` / `193.98 ms` | PASS |
| `idle_3box` 144 Hz frame CPU (`mean` / `p95` / `max`) | `p95 <= 2.0 ms`, `draw_ok = true` | `0.555 ms` / `1.065 ms` / `6.075 ms` (`draw_ok=true`) | PASS |
| `idle_3box` Private Working Set (3 boxes + 60 icons) | `<= 30.000 MB` (`30,000,000 B`) | `23,019,520 B` (`23.020 MB` / `21.953 MiB`) | PASS |
| `idle_3box` Working Set / Commit | Reported honestly | `70.352 MiB` / `68.047 MiB` | Measured |
| `idle_3box` Idle CPU / GPU (`PDH`) | `<= 0.05%` / `<= 0.05%` | `0.0000%` CPU / `0.0000%` GPU (`pdh_ok=true`) | PASS |
| `idle_3box` Wakeups (`loop` / `PDH mean` / `PDH steady`) | `<= 1.0/s` | `0/5` (`0.000/s`) / `0.000/s` mean / `0.000/s` steady | PASS |
| `idle_3box` Idle Disk Write Ops | `0` ops | `0` ops | PASS |
| `cycles_100` (100 DComp surface create/draw/destroy) | Delta `<= 2.0 MiB`, `0` leaks | `13.824 -> 14.160 MiB` (`+0.336 MiB`), `mean=3.52 ms`, `p95=4.62 ms`, `leaked_windows=0` | PASS |
| `box_1000` (1,000 items, `IconCache` 512 / 8 MiB, 144 Hz scroll) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB`, `20/20` tiles, `evictions > 0` | `mean=0.653 ms`, `p95=0.887 ms`, `max=8.051 ms`, `evictions=143`, `min_tiles=20/20`, `blank_tiles=0`, `cache=512` (`4,145,152 B`), `PWS=29,167,616 B` (`29.168 MB` / `27.816 MiB`) | PASS |
| Cleanup (`leftover_deskr_windows` / `leftover_temp_dirs`) | `0` / `0` | `0` / `0` | PASS |

### Headless CI Mode (`cargo xtask perf-gate --ci`)

| Check / Metric | §2 / §7 Budget | Measured Result | Status |
|---|---|---|---|
| Stripped `deskr.exe` size | `<= 12.000 MB` | `250,880 B` (`0.251 MB` / `0.239 MiB`) | PASS |
| `deskr.exe --host` stub (`cold` / `warm_median`) | `<= 1000.0` / `<= 500.0 ms` | `11.27 ms` / `9.70 ms` | PASS |
| `ci_micro` (1,000 items x 144 frames CPU + `IconCache` + WARP smoke) | `p95 <= 2.0 ms`, `PWS <= 30.0 MB` | `mean=0.012 ms`, `p95=0.013 ms`, `max=0.042 ms`, `cache=512/512`, `evictions=906`, `warp_smoke_ok=true`, `PWS=9,502,720 B` (`9.503 MB` / `9.062 MiB`) | PASS |
| Live `WinSta0\Default` & PDH GPU checks | Live-only | `SKIPPED (--ci)` printed explicitly | Skipped |

## Consequences and Caveats

- **Phase 1+ Evolution**: As Phase 1 (`Boxes MVP`) and Phase 3 (`Widgets` `<= 50 MB` tier, `Island`) implement real IPC telemetry and multi-feature windows in `deskr --host`, `perf-gate` will add live `--host` IPC scenario probes alongside `s6_spike` without rewriting `perf_budget`.
- **Default `5 s` Idle vs `--soak` (`600 s`)**: Routine `cargo xtask perf-gate` invocations default to `5 s` idle for fast developer iteration, while `--soak` exercises the full 10-minute (`600 s`) `prompt.md` §7 idle window for pre-release phase gates.
- **Cold Launch & Hardware Caveats**: Standard-user `cold_launch_ms` measures first post-build process launch and first-time D3D11/D2D/DWrite/COM warm-up rather than kernel Standby List eviction. Integrated GPUs and multi-DPI monitors (`125%–200%`) remain tracked in `docs/QA.md`.
- **1,000-Item Cache Headroom**: With 512 simultaneous `48x48` `ID2D1Bitmap1` uploads resident (`4.15 MB` CPU cache + D2D/D3D11 driver backing), `box_1000` PWS reached `29.168 MB` (`97.23%` of the `30.0 MB` SI target, `92.72%` of `30.0 MiB`). Phase 1 should consider tighter active bitmap caps (e.g. `256` GPU bitmaps or on-demand GPU upload for off-viewport items) if additional UI Chrome increases baseline PWS.
- **Safety Invariants**: Zero `EmptyWorkingSet` or `SetProcessWorkingSetSize` calls exist in the repository; all `xtask` code preserves `#![forbid(unsafe_code)]`; and `cargo xtask lint-deps` continues to prohibit in-context WinEvent hooks across all source and documentation files.
