# E2E Test Suite Ready (v1.0)

## Test Runner

- **Workspace**: `tests/e2e/Cargo.toml` (standalone opaque-box Cargo workspace; zero product crate imports, `#![forbid(unsafe_code)]`, `MIT OR Apache-2.0` via `tests/e2e/deny.toml`)
- **Primary Authoritative Release Gate (`M-Final`)**:
  `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --phase all --strict`
- **Inventory & Validation Commands**:
  - List all tests: `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --list`
  - Filter by tier (`1..5|all`): `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --list --tier 5`
  - Filter by feature (`F1..F14|F19`): `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --feature F1`
  - Runner self-test: `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --self-test`
  - Full strict dry-run: `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --dry-run --strict --phase all`
  - Override target binary: `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --deskr-bin <path/to/deskr.exe> --phase <0..4|all>`
  - Machine-readable report: `cargo run --manifest-path tests/e2e/Cargo.toml --locked -p deskr-e2e-runner -- --phase <0..4|all> --json <path>`
  - Workspace unit/integration checks: `cargo test --manifest-path tests/e2e/Cargo.toml --locked --workspace -- --test-threads=1`
- **Environment**: Set `CARGO_TARGET_DIR` outside OneDrive (e.g. `$env:USERPROFILE\.cache\deskr-target-e2e`) and ensure `cargo` is on `PATH`.

## Coverage Summary

| Tier | Description | Count | Required Minimum | Status |
|---|---|---|---|---|
| Tier 1 (`T1`) | Feature happy-path opaque-box tests | 90 | >= 75 (`>= 5` per active feature) | PASS |
| Tier 2 (`T2`) | Boundary, invalid input, error & recovery tests | 90 | >= 75 (`>= 5` per active feature) | PASS |
| Tier 3 (`T3`) | Cross-feature pairwise interaction tests | 15 | >= 15 (`1` per active feature) | PASS |
| Tier 4 (`T4`) | Real-world end-to-end workload scenarios | 8 | >= 8 (`T4-01`..`T4-08`) | PASS |
| Tier 5 (`T5`) | Adversarial IPC, parser, crash & safety tests | 10 | >= 10 (`T5-01`..`T5-10`) | PASS |
| **Total** | **Complete v1.0 opaque-box E2E suite** | **213** | **>= 183** | **PASS** |

## Feature Checklist (15 Active v1.0 Features)

Note: Columns `T1`, `T2`, `T3`, `T4`, `T5`, and `Primary Total` match the runner's exact primary-feature registration counts (`90 + 90 + 15 + 8 + 10 = 213`). Post-v1.0 features (`F15`–`F18`) are deferred per `docs/PLAN.md` v2.0.

| Feature | Area | Name | `min_phase` | T1 | T2 | T3 | T4 | T5 | Primary Total | Pairwise, Workload & Adversarial Coverage |
|---|---|---|---|---|---|---|---|---|---|---|
| F1 | Area A | CLI & Process Model | Phase0..Phase1 | 6 | 6 | 1 | 0 | 3 | 16 | `T3-01`, `T4-01`, `T4-02`, `T4-07`, `T5-01`..`T5-03` |
| F2 | Area A | Persistence, Config & Portable Mode | Phase0..Phase1 | 6 | 6 | 1 | 1 | 1 | 15 | `T3-03`, `T4-01`, `T4-05`, `T4-06`, `T5-07` |
| F3 | Area A | Guard, R3 Restoration & Safe Mode | Phase0..Phase1 | 6 | 6 | 1 | 1 | 1 | 15 | `T3-02`, `T4-02`, `T4-07`, `T5-08` |
| F4 | Area A | Packaging, Tooling & Compliance | Phase0..Phase4 | 6 | 6 | 1 | 1 | 1 | 15 | `T3-04`, `T4-07`, `T4-08`, `T5-10` |
| F5 | Area B | Box/Tab/Item Model | Phase1 | 6 | 6 | 1 | 1 | 0 | 14 | `T3-05`, `T4-01`, `T4-03`, `T4-06` |
| F6 | Area B | Tab Sources & Opt-In Inbox Routing | Phase1 | 6 | 6 | 1 | 0 | 0 | 13 | `T3-06`, `T4-01` |
| F7 | Area B | Sorting & In-Box Filter | Phase1 | 6 | 6 | 1 | 0 | 0 | 13 | `T3-07`, `T4-01`, `T4-06` |
| F8 | Area B | Window Lifecycle, Layout & Snapshots | Phase0..Phase1 | 6 | 6 | 1 | 1 | 0 | 14 | `T3-08`, `T4-01`, `T4-02`, `T4-03`, `T4-06` |
| F9 | Area B | Interaction, Icons & Surface-Verified Safety | Phase0..Phase3 | 6 | 6 | 1 | 0 | 1 | 14 | `T3-09`, `T4-03`, `T5-09` |
| F10 | Area B | Box Appearance & Frosted Glass | Phase2 | 6 | 6 | 1 | 0 | 0 | 13 | `T3-10`, `T4-04` |
| F11 | Area C | Local Wallpapers Engine & Auto-Pause | Phase2 | 6 | 6 | 1 | 0 | 0 | 13 | `T3-11`, `T4-04` |
| F12 | Area C | Cursors, Live Preview & Transactional Restore | Phase2 | 6 | 6 | 1 | 0 | 1 | 14 | `T3-12`, `T4-02`, `T4-04`, `T5-05` |
| F13 | Area C | Themes & System Personalization | Phase2 | 6 | 6 | 1 | 1 | 1 | 15 | `T3-13`, `T4-04`, `T5-04` |
| F14 | Area C | Widget Host & 4 Core Widgets | Phase3 | 6 | 6 | 1 | 1 | 1 | 15 | `T3-14`, `T4-05`, `T5-06` |
| F19 | Area D | Accessibility & Arabic RTL Localization | Phase0..Phase4 | 6 | 6 | 1 | 1 | 0 | 14 | `T3-15`, `T4-05`, `T4-08` |
| **Total** | **A-D** | **All 15 v1.0 Features (`F1`-`F14`, `F19`)** | **Phase0..Phase4** | **90** | **90** | **15** | **8** | **10** | **213** | **15 Pairwise + 8 Workloads + 10 Adversarial** |

## Notes

- **Capability Gating (`--phase <0..4|all>`)**: Each test case declares `min_phase` (`Phase0`..`Phase4`). Running `--phase N` executes all cases with `min_phase <= N` live (`Passed` or `Failed`) and records later-phase cases (`min_phase > N`) as `SkippedCapability` without masking regressions or faking passes. Use `--phase all` (equivalent to `--phase 4`) to evaluate the complete v1.0 surface.
- **Strict Mode (`--strict`)**: By default, `deskr-e2e-runner` exits `0` when `failed == 0`. Passing `--strict` additionally requires `skipped_capability == 0`, making `--phase all --strict` the authoritative release verification gate (`M-Final`).
- **Sandbox & Process Isolation**: All tests run inside ephemeral `SandboxEnv` directories (`portable.flag`, `DESKR_TEST_HEADLESS_DESKTOP=1`, isolated `APPDATA`/`LOCALAPPDATA`/`USERPROFILE`/`DESKR_JOURNAL_PATH`) with RAII `Drop` cleanup, zero in-context WinEvent hooks, zero Win32 crate dependencies inside `tests/e2e/`, and zero contamination of the live user desktop or registry.
