# Dependency Ledger

All external dependencies in `deskr` must comply with `MIT OR Apache-2.0` compatibility rules enforced via `deny.toml` (`cargo deny check`), preferring Windows OS facilities over bundled third-party libraries in the resident `--host` binary (`prompt.md` §2, §7).

## Direct Dependencies

| Crate | Version Spec | Purpose | Used By | Release Size Impact | License | Maintenance | Notes |
|---|---|---|---|---|---|---|---|
| `thiserror` | `2.0.21` | Ergonomic error derivation in library crates | `deskr-core`, `deskr-platform`, `deskr-ipc`, `deskr-plugin-api`, `deskr-plugin-host`, `deskr-features`, `deskr-ui-kit`, `deskr-render-d2d`, `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker` | Minimal (proc-macro compile-time only) | `MIT OR Apache-2.0` | Active | Required by §9 error policy |
| `anyhow` | `1.0.105` | Application error context in binary crates | `deskr` (`crates/app`), `xtask` | Small | `MIT OR Apache-2.0` | Active | Restricted strictly to binaries per §9 |
| `serde` | `1.0.229` (`derive`) | Serialization for domain models, manifests, IPC frames, metadata parsing, and S6 report schema | `deskr-core`, `deskr-plugin-api`, `deskr-ipc`, `xtask`, `deskr` (`[dev-dependencies]` for `s6_spike`) | Small (`0 B` added to `deskr.exe` via dev-dep) | `MIT OR Apache-2.0` | Active | Transitive `unicode-ident` uses `(MIT OR Apache-2.0) AND Unicode-3.0` |
| `serde_json` | `1.0.154` | Atomic `journal.json` persistence, IPC framing, `cargo metadata` parsing, and S6 `perf-gate` JSON reports | `deskr-core`, `deskr-ipc`, `xtask`, `deskr` (`[dev-dependencies]` for `s6_spike`) | Small (`0 B` added to `deskr.exe` via dev-dep) | `MIT OR Apache-2.0` | Active | Re-evaluate binary vs JSON IPC framing in Phase 1 |
| `tracing` | `0.1.44` | Structured diagnostics and compile-time filtered logging | `deskr-platform-windows`, `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker`, `deskr` | Small | `MIT` | Active | Zero allocations when filtered |
| `windows` | `0.62.2` | Win32 desktop-layer windows, `WINEVENT_OUTOFCONTEXT` hooks, shell icon extraction, OLE drag-and-drop, desktop/icon state, `ProcessWatchdog`, process metrics/I/O, and Direct2D/DirectWrite/DirectComposition rendering | `deskr-platform-windows`, `deskr-render-d2d` (`cfg(windows)` dependencies and dev-dependencies) | Minimal (raw `windows-link` import thunks) | `MIT OR Apache-2.0` | Active | Strictly isolated to `deskr-platform-windows` and `deskr-render-d2d` (`cfg(windows)`); aligns on `syn v2.0.119` |
| `windows-core` | `0.62.2` | COM `#[implement]` proc-macro support and `HRESULT`/`Interface` types for OLE `IDataObject`/`IDropTarget`/`IDropSource` | `deskr-platform-windows` (direct) and transitive via `windows` | Minimal (reuses already-locked `windows` dep) | `MIT OR Apache-2.0` | Active | Direct dep required for `::windows_core::` expansion in `windows-implement` |
| `windows-numerics` | `0.3.1` | `Matrix3x2` 2D transforms for Direct2D surface drawing | `deskr-render-d2d` (`cfg(windows)`) and transitive via `windows` | Minimal (value types only) | `MIT OR Apache-2.0` | Active | Direct dep in `deskr-render-d2d`; shared with `windows` `0.62.2` |

## Transitive `windows` 0.62.2 Packages

- `windows-collections v0.3.2` (`MIT OR Apache-2.0`)
- `windows-core v0.62.2` (`MIT OR Apache-2.0`)
- `windows-future v0.3.2` (`MIT OR Apache-2.0`)
- `windows-implement v0.60.2` (`MIT OR Apache-2.0`)
- `windows-interface v0.59.3` (`MIT OR Apache-2.0`)
- `windows-link v0.2.1` (`MIT OR Apache-2.0`)
- `windows-numerics v0.3.1` (`MIT OR Apache-2.0`)
- `windows-result v0.4.1` (`MIT OR Apache-2.0`)
- `windows-strings v0.5.1` (`MIT OR Apache-2.0`)
- `windows-threading v0.2.1` (`MIT OR Apache-2.0`)

## Transitive License and Duplicate Notes

- **`unicode-ident v1.0.27`** (pulled in by `proc-macro2` via `serde_derive`, `thiserror-impl`, `windows-implement`, and `windows-interface`): licensed under `(MIT OR Apache-2.0) AND Unicode-3.0`. `Unicode-3.0` is an OSI-approved permissive license for Unicode character tables and is explicitly permitted in `deny.toml`.
- **`memchr v2.8.3`** (pulled in transitively via `serde_json`, alongside `itoa v1.0.19` and `zmij v1.0.23`): dual-licensed `Unlicense OR MIT`, satisfied cleanly under `MIT`.
- **`syn` dual-version (`v2.0.119` and `v3.0.10`)**: `tracing-attributes`, `windows-implement`, and `windows-interface` depend on `syn v2.0.119`, while `serde_derive` and `thiserror-impl` depend on `syn v3.0.10`. Both are compile-time proc-macro dependencies only (`0 B` runtime/binary impact) and emit a non-fatal duplicate notice in `cargo tree -d` / `cargo deny check`.
