# E2E Test Infra: deskr (v1.0)

## Test Philosophy

`deskr` is verified through an independent, opaque-box End-to-End (E2E) test workspace under `tests/e2e/`, completely decoupled from the root `deskr` Cargo workspace (`Cargo.toml`, `Cargo.lock`, `crates/`, `xtask/`). Tests interact strictly with observable product surfaces -- CLI entrypoints (`deskr.exe`), child process lifecycles, per-user named-pipe IPC (`\\.\pipe\deskr-<sid>-v1`), `deskr.redb` / `config.toml` / `motion.toml` / `journal.json` files, `portable.flag` isolation, repository compliance gates, and UI/rendering outputs -- without importing internal product crates or mocking internal state.

Core principles:

1. **Zero Host Contamination (`SandboxEnv`)**: Every test runs in a unique, ephemeral sandbox directory with isolated `APPDATA`, `LOCALAPPDATA`, `USERPROFILE`, `DESKR_JOURNAL_PATH`, `DESKR_TEST_HEADLESS_DESKTOP=1`, and staged `portable.flag` binaries. An RAII `Drop` guard removes every sandbox directory on pass, fail, or panic. Live E2E runs never hide or mutate `WinSta0\Default` desktop icons, live user wallpapers, or live `HKCU\Control Panel\Cursors` settings.
2. **Honest Capability Gating (`PhaseTarget`)**: `deskr` v1.0 is built incrementally across Phases 0-4 (`docs/PLAN.md` v2.0). Tests declare their required `min_phase` (`Phase0`..`Phase4`). When running `--phase N`, tests with `min_phase <= N` run live and must pass (`Passed`) or fail loudly (`Failed`); tests gated to later phases (`min_phase > N`) report `SkippedCapability` explicitly without faking success or masking regressions.
3. **Strict Engineering Discipline**: Every crate in `tests/e2e/` enforces `#![forbid(unsafe_code)]`, `MIT OR Apache-2.0` dependency compliance (`deny.toml`), `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`, `<= 400` lines per file, zero Win32 crates (`windows`/`windows-sys`), zero copied OSS code, and zero emojis.
4. **Process-Isolation Compliance**: Compliance probes verify `SetWinEventHook` uses `WINEVENT_OUTOFCONTEXT` exclusively and scan workspace sources dynamically for banned in-context WinEvent hooks without embedding the banned identifier literally.

---

## v1.0 Feature Inventory

`docs/PLAN.md` v2.0 scopes `deskr` v1.0 to **15 active product features** (`F1`-`F14` and `F19`) across 4 feature areas (`A`-`D`). Post-v1.0 features (`F15` Depth-Effect Clock, `F16` Island & Live Activities, `F17` Extension System & SDK, and `F18` Global Search & Launcher) are deferred from the v1.0 E2E suite.

| Feature ID | Area | Feature Name | E2E Suite Crate | Phase Gate (`min_phase`) | Tier 1 | Tier 2 | Tier 3 | Tier 4 | Tier 5 |
|---|---|---|---|---|---|---|---|---|---|
| `F1` | Area A | CLI & Process Model (`--host`, `--center`, `--guard`, `--worker`, `--restore-defaults`, `--shutdown`, mutex, IPC) | `suite-core` | `Phase0`..`Phase1` | 6 | 6 | 1 | Yes | 3 |
| `F2` | Area A | Persistence, Config & Portable Mode (`deskr.redb`, `journal.json`, `.bak`, quarantine, `config.toml`, `motion.toml`, `portable.flag`) | `suite-core` | `Phase0`..`Phase1` | 6 | 6 | 1 | 1 | 1 |
| `F3` | Area A | Guard, R3 Restoration & Safe Mode (`--guard`, R3 5-scenario matrix, startup self-heal, 3-in-5m Safe Mode, PII-scrubbed logs) | `suite-core` | `Phase0`..`Phase1` | 6 | 6 | 1 | 1 | 1 |
| `F4` | Area A | Packaging, Tooling & Compliance (`lint-deps`, `perf-gate`, `cargo-deny`, CI, `portable.zip`/installer/`winget`/SBOM/SHA256, opt-in updates) | `suite-core` | `Phase0`..`Phase4` | 6 | 6 | 1 | 1 | 1 |
| `F5` | Area B | Box/Tab/Item Model (empty-by-default CRUD, `FileId` + path fallback, rename tracking, missing-item cleanup, unbounded dynamic scroll) | `suite-boxes` | `Phase1` | 6 | 6 | 1 | 1 | - |
| `F6` | Area B | Tab Sources & Opt-In Inbox Routing (`Manual`, `FolderPortal`, `RuleBased` tabs; opt-in Inbox routing disabled by default) | `suite-boxes` | `Phase1` | 6 | 6 | 1 | Yes | - |
| `F7` | Area B | Sorting & In-Box Filter (9 sort modes + instant in-box filter) | `suite-boxes` | `Phase1` | 6 | 6 | 1 | Yes | - |
| `F8` | Area B | Window Lifecycle, Layout & Snapshots (desktop z-order, `Win+D`, Explorer restart, DPI, snap, `BoxFrozen`, auto/named snapshots) | `suite-boxes` | `Phase0`..`Phase1` | 6 | 6 | 1 | 1 | - |
| `F9` | Area B | Interaction, Icons & Surface-Verified Safety (OLE D&D, multi-select, key nav, rename, `IContextMenu`, `IconCache`, surface-verified icon safety) | `suite-boxes` | `Phase0`..`Phase3` | 6 | 6 | 1 | Yes | 1 |
| `F10` | Area B | Box Appearance & Frosted Glass (color, active/away alpha, title visibility modes, `--worker` pre-blurred glass) | `suite-boxes` | `Phase2` | 6 | 6 | 1 | Yes | - |
| `F11` | Area C | Local Wallpapers Engine & Auto-Pause (`IDesktopWallpaper` static/slideshow/Day-Night, 6 auto-pause rules, 17 `CC0-1.0` assets) | `suite-visual-widgets` | `Phase2` | 6 | 6 | 1 | Yes | - |
| `F12` | Area C | Cursors, Live Preview & Transactional Restore (17 cursor roles, `.cur`/`.ani`/SVG `--worker`, 8 `MIT` packs, journaled restore) | `suite-visual-widgets` | `Phase2` | 6 | 6 | 1 | Yes | 1 |
| `F13` | Area C | Themes & System Personalization (`.deskrtheme` stored-ZIP import/export, preview, apply/revert, user-mode taskbar/icon tweaks) | `suite-visual-widgets` | `Phase2` | 6 | 6 | 1 | 1 | 1 |
| `F14` | Area C | Widget Host & 4 Core Widgets (single-process `WidgetHost`: `Clock`, `DateCalendar` with `.ics` import, `Notes`, `Pomodoro`) | `suite-visual-widgets` | `Phase3` | 6 | 6 | 1 | 1 | 1 |
| `F19` | Area D | Accessibility & Arabic RTL Localization (Win32 UIA, keyboard nav, WCAG `>= 4.5:1` contrast, OS motion/HC/scale, `en` LTR + `ar` RTL) | `suite-island-ext-a11y` | `Phase0`..`Phase4` | 6 | 6 | 1 | 1 | - |

---

## Test Architecture

### Directory Layout

```text
tests/e2e/
  Cargo.toml                  # Standalone workspace (edition = "2024", MIT OR Apache-2.0, 7 crates)
  Cargo.lock                  # Independent lockfile (root Cargo.toml/Cargo.lock untouched)
  deny.toml                   # Standalone license, ban, and source verification rules
  TEST_INFRA.md               # Canonical v1.0 E2E test infrastructure specification
  TEST_READY.md               # Authoritative v1.0 E2E inventory & execution summary
  fixtures/
    m1/                       # Area A (F1-F4) declarative TOML/JSON fixtures
    m2/                       # Area B (F5-F10) declarative TOML/JSON fixtures
    m3/                       # Area C (F11-F14) declarative TOML/JSON/SVG/ICS fixtures
    m4/                       # Area D (F19) accessibility & RTL contrast matrix
    m5/                       # Cross-feature pairwise, workload, and adversarial fixtures
  crates/
    harness/                  # deskr-e2e-harness: types, SandboxEnv, LiveHostSession, probes, report
    runner/                   # deskr-e2e-runner: CLI entrypoint & self-test harness
    suite-core/               # deskr-e2e-suite-core: Area A (F1-F4) Tiers 1 & 2 (48 cases)
    suite-boxes/              # deskr-e2e-suite-boxes: Area B (F5-F10) Tiers 1 & 2 (72 cases)
    suite-visual-widgets/     # deskr-e2e-suite-visual-widgets: Area C (F11-F14) Tiers 1 & 2 (48 cases)
    suite-island-ext-a11y/    # deskr-e2e-suite-island-ext-a11y: Area D (F19) Tiers 1 & 2 (12 cases)
    suite-cross-workloads/    # deskr-e2e-suite-cross-workloads: Tiers 3, 4 & 5 (33 cases)
```

### Runner CLI Flags (`deskr-e2e-runner`)

| Flag | Values | Purpose |
|---|---|---|
| `--deskr-bin <path>` | Path to `deskr.exe` | Overrides automatic binary discovery (`DESKR_BIN`, target cache, `PATH`) |
| `--phase <0..4\|all>` | `0`..`4` or `all` (default `0`) | Sets active `PhaseTarget` capability ceiling (`all` targets `Phase4`) |
| `--tier <1..5\|all>` | `1`..`5` or `all` (default `all`) | Filters tests by `Tier` (`Tier1Feature`..`Tier5Adversarial`) |
| `--feature <F1..F14\|F19>` | Active `FeatureId` (repeatable) | Filters tests by one or more active v1.0 `FeatureId` values |
| `--dry-run` | Flag | Validates metadata, sandbox creation/cleanup, and fixture parsing without spawning `deskr.exe` |
| `--self-test` | Flag | Runs internal integrity checks (CLI parsing, sandbox `Drop`, capability gating, fixture schemas, coverage thresholds) |
| `--list` | Flag | Prints deterministic inventory of registered tests matching active filters |
| `--json <path>` | File path | Writes deterministic JSON `RunReport` to `<path>` |
| `--strict` | Flag | Fails with non-zero exit if any selected test returns `SkippedCapability` in addition to `Failed` |
| `--help` / `-h` | Flag | Prints runner usage and exits `0` |

### `PhaseTarget` Capability Gating & `TestOutcome` Semantics

Every `TestCase` declares `min_phase: PhaseTarget` (`Phase0`..`Phase4`) and executes through `TestContext`:

- **`Passed { detail }`**: All opaque-box assertions succeeded within timeout and sandbox bounds with zero leaked artifacts.
- **`SkippedCapability { required_phase, reason }`**: Emitted when `active_phase < case.min_phase` OR when an explicit runtime host capability check cannot run on a constrained host. Never used to mask a failure on an enabled phase (`active_phase >= case.min_phase`).
- **`Failed { reason }`**: Assertion failure, non-zero unexpected exit, panic/crash, timeout, leaked child process/temp dir, or missing capability at an enabled phase.

Exit code rules:
- Standard mode: exits `0` iff `failed == 0`.
- `--strict` mode (and `M-Final` `--phase all --strict`): exits `0` iff `failed == 0 && skipped_capability == 0`.

---

## Real-World Workloads (Tier 4) & Adversarial Cases (Tier 5)

### Tier 4 End-to-End Workloads (`T4-01`-`T4-08`)

1. **`T4-01` -- Portable USB First-Run Developer Workspace (`F5, F1, F2, F6, F7, F8`)**: Stage portable binary with `portable.flag`, launch `--host`, configure developer `FolderPortal` box, verify `deskr.redb` persistence across restart with zero `%LOCALAPPDATA%\deskr` contamination.
2. **`T4-02` -- Host Force-Kill Crash Recovery & 3-in-5m Safe Mode Escalation (`F3, F1, F8, F12`)**: Terminate `--host` abruptly, verify `--guard` restores state within `<= 2 s`, trigger 3-in-5m crash ring-buffer latch into Safe Mode, and verify `ClearSafeMode` recovery.
3. **`T4-03` -- Multi-Box Spatial Layout, Freeze Lock, Auto-Snapshot, and Restore (`F8, F5, F9`)**: Create multi-box spatial layout, verify `BoxFrozen` rejects moves, delete a box (`BeforeDeleteBox` auto-snapshot), and restore layout via `RestoreSnapshot`.
4. **`T4-04` -- Theme Bundle Lifecycle, SVG Cursors, Slideshow Import, and Revert (`F13, F10, F11, F12`)**: Rasterize SVG cursors via `--worker`, import and export a `.deskrtheme` bundle with wallpaper, and revert cleanly via `RevertTheme`.
5. **`T4-05` -- 4 Core Widgets Productivity Session (`F14, F2, F19`)**: Run `Clock`, `DateCalendar` (with `.ics` schedule import), `Notes`, and running `Pomodoro` concurrently inside single-process `--host`.
6. **`T4-06` -- Config Hot-Reload, Debounced Persistence & Snapshot Rollback (`F2, F5, F7, F8`)**: Hot-reload `config.toml` (`ar`) and `motion.toml`, verify `BeforeDeleteBox` auto-snapshot and `deskr.redb` + `.bak` persistence, and roll back to named baseline snapshot.
7. **`T4-07` -- Packaging, Winget Manifests, Asset Attribution, and PII-Scrubbed Diagnostics (`F4, F1, F3`)**: Verify `winget` manifests, `assets/THIRD_PARTY_ASSETS.md`, `SECURITY.md`, opt-in-off updates (`check_for_updates = false`), and PII-scrubbed `GetDiagnosticReport`.
8. **`T4-08` -- Accessibility High Contrast >=4.5:1, Arabic RTL Preset, and `xtask lint-deps` Gate (`F19, F4`)**: Execute `cargo xtask lint-deps` and apply the High Contrast + Arabic RTL first-run preset end-to-end.

### Tier 5 Adversarial, Security & Boundary Stress (`T5-01`-`T5-10`)

1. **`T5-01` (`F1`)**: Oversized `> 1 MiB` IPC frame header rejected without crashing or wedging `--host`.
2. **`T5-02` (`F1`)**: Truncated 2-byte IPC header and mid-frame JSON EOF handled cleanly without hanging `--host`.
3. **`T5-03` (`F1`)**: Unauthenticated `Shutdown` before `Hello` handshake rejected safely while `--host` stays alive.
4. **`T5-04` (`F13`)**: Malicious `.deskrtheme` zip-slip (`../../`) and `u32::MAX` zip-bomb rejected with zero escaped files.
5. **`T5-05` (`F12`)**: Integer-overflow `.ani` RIFF header and external `file://` entity / `NaN` SVG cursor rejected safely.
6. **`T5-06` (`F14`)**: Oversized (`> 512 KiB`) and malformed RFC 5545 `.ics` rejected without harming sibling widgets.
7. **`T5-07` (`F2`)**: Double-corrupt `deskr.redb` + `journal.json` quarantined and recovered cleanly without panic.
8. **`T5-08` (`F3`)**: Rapid 3-in-5m crash ring-buffer latches Safe Mode, disables widgets, blocks icon hide, and clears via `ClearSafeMode`.
9. **`T5-09` (`F9`)**: Surface-verified desktop-icon safety keeps `desktop_icons_hidden == false` with `0` boxes or hidden box surfaces.
10. **`T5-10` (`F4`)**: Repo-wide zero-injection (`WINEVENT_OUTOFCONTEXT`), zero-emoji, zero-`!` in `locales/`, and zero-trademark audit.

---

## Coverage Thresholds

Minimum test inventory thresholds enforced by `deskr-e2e-runner -- --self-test` across the 15 v1.0 features:

| Tier | Description | Delivered | Minimum Threshold | Formula / Rule |
|---|---|---|---|---|
| **Tier 1 (`Tier1Feature`)** | Feature happy-path opaque-box tests | `90` | `>= 75` | `>= 5` per feature across `15` v1.0 features (`6 * 15 = 90`) |
| **Tier 2 (`Tier2Boundary`)** | Boundary, invalid input, error & recovery tests | `90` | `>= 75` | `>= 5` per feature across `15` v1.0 features (`6 * 15 = 90`) |
| **Tier 3 (`Tier3Pairwise`)** | Cross-feature pairwise interaction tests | `15` | `>= 15` | `1` primary pairwise case per active v1.0 feature (`T3-01`..`T3-15`) |
| **Tier 4 (`Tier4Workload`)** | End-to-end real-world application workloads | `8` | `>= 8` | `max(5, ceil(15 / 2)) = 8` scenarios (`T4-01`..`T4-08`) |
| **Tier 5 (`Tier5Adversarial`)** | Adversarial IPC, parser, crash & safety tests | `10` | `>= 10` | `10` security/resilience stress cases (`T5-01`..`T5-10`) |
| **Total** | Complete v1.0 opaque-box E2E suite | **`213`** | **`>= 183`** | `90 + 90 + 15 + 8 + 10 = 213` |
