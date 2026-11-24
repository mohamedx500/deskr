# Dependency Ledger

All external dependencies in `deskr` must comply with `MIT OR Apache-2.0` compatibility rules enforced via `deny.toml` (`cargo deny check`), preferring Windows OS facilities over bundled third-party libraries in the resident `--host` binary (`prompt.md` §2, §7).

## Direct Dependencies

| Crate | Version Spec | Purpose | Used By | Release Size Impact | License | Maintenance | Notes |
|---|---|---|---|---|---|---|---|
| `thiserror` | `2.0.21` | Ergonomic error derivation in library crates | `deskr-core`, `deskr-platform`, `deskr-ipc`, `deskr-plugin-api`, `deskr-plugin-host`, `deskr-features`, `deskr-ui-kit`, `deskr-render-d2d`, `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker` | Minimal (proc-macro compile-time only) | `MIT OR Apache-2.0` | Active | Required by §9 error policy |
| `anyhow` | `1.0.105` | Application error context in binary crates | `deskr` (`crates/app`), `xtask` | Small | `MIT OR Apache-2.0` | Active | Restricted strictly to binaries per §9 |
| `serde` | `1.0.229` (`derive`) | Serialization for domain models, manifests, IPC frames, and metadata parsing | `deskr-core`, `deskr-plugin-api`, `deskr-ipc`, `xtask` | Small | `MIT OR Apache-2.0` | Active | Transitive `unicode-ident` uses `(MIT OR Apache-2.0) AND Unicode-3.0` |
| `serde_json` | `1.0.154` | Atomic `journal.json` persistence, IPC framing, and `cargo metadata` parsing | `deskr-core`, `deskr-ipc`, `xtask` | Small | `MIT OR Apache-2.0` | Active | Re-evaluate binary vs JSON IPC framing in Phase 1 |
| `tracing` | `0.1.44` | Structured diagnostics and compile-time filtered logging | `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker`, `deskr` | Small | `MIT` | Active | Zero allocations when filtered |
| `windows` | `0.62.2` | Win32 desktop-layer windows, `WINEVENT_OUTOFCONTEXT` hooks, shell icon extraction, OLE drag-and-drop, desktop/icon state, `ProcessWatchdog` | `deskr-platform-windows` | Minimal (raw `windows-link` import thunks) | `MIT OR Apache-2.0` | Active | Strictly isolated to `deskr-platform-windows` (`cfg(windows)`); aligns on `syn v2.0.119` |
| `windows-core` | `0.62.2` | COM `#[implement]` proc-macro support and `HRESULT`/`Interface` types for OLE `IDataObject`/`IDropTarget`/`IDropSource` | `deskr-platform-windows` | Minimal (reuses already-locked `windows` dep) | `MIT OR Apache-2.0` | Active | Direct dep required for `::windows_core::` expansion in `windows-implement` |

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

## Transitive License Notes

- `unicode-ident` (pulled in by `proc-macro2` via `serde_derive`, `thiserror-impl`, `windows-implement`, and `windows-interface`) is licensed under `(MIT OR Apache-2.0) AND Unicode-3.0`. `Unicode-3.0` is an OSI-approved permissive license for Unicode character tables and is explicitly permitted in `deny.toml`.
