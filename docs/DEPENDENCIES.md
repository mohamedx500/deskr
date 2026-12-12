# Dependency Ledger

All external dependencies in `deskr` must comply with `MIT OR Apache-2.0` compatibility rules enforced via `deny.toml` (`cargo deny check`), preferring Windows OS facilities over bundled third-party libraries in the resident `--host` binary. Zero external crates were added during M1.4–M2.4.

## Direct Dependencies

| Crate | Version Spec | Purpose | Used By | Release Size Impact | License | Maintenance | Notes |
|---|---|---|---|---|---|---|---|
| `thiserror` | `2.0.21` | Ergonomic error derivation in library crates | `deskr-core`, `deskr-platform`, `deskr-ipc`, `deskr-features`, `deskr-ui-kit`, `deskr-render-d2d`, `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker` | Minimal (proc-macro compile-time only) | `MIT OR Apache-2.0` | Active | Required by §9 error policy |
| `anyhow` | `1.0.105` | Application error context in binary crates | `deskr` (`crates/app`), `xtask` | Small | `MIT OR Apache-2.0` | Active | Restricted strictly to binaries per §9 |
| `serde` | `1.0.230` (`derive`) | Serialization for domain models, IPC frames, metadata parsing, and S6 report schema | `deskr-core`, `deskr-ipc`, `deskr-features`, `xtask`, `deskr` (`[dev-dependencies]` for `s6_spike`) | Small (`0 B` added to `deskr.exe` via dev-dep) | `MIT OR Apache-2.0` | Active | Transitive `unicode-ident` uses `(MIT OR Apache-2.0) AND Unicode-3.0` |
| `serde_json` | `1.0.157` | Atomic `journal.json` persistence, `redb` value encoding, `[len: u32 LE][JSON]` IPC framing, `cargo metadata` parsing, and S6 `perf-gate` JSON reports | `deskr-core`, `deskr-ipc`, `deskr-features`, `xtask`, `deskr` (`[dev-dependencies]` for `s6_spike`) | Small (`0 B` added to `deskr.exe` via dev-dep) | `MIT OR Apache-2.0` | Active | Paired with `redb` (`ADR-0005`) and length-prefixed IPC (`ADR-0006`); fixes `RUSTSEC-2026-0659` |
| `toml` | `1.2.2+spec-1.1.0` (`parse`, `display`, `serde`, `std`) | Schema-validated human-editable `config.toml`, `motion.toml`, and embedded `locales/{en,ar}.toml` parsing | `deskr-core`, `deskr-features` | Minimal (pure Rust, `0` C deps) | `MIT OR Apache-2.0` | Active | Added in M1.1 (`toml_datetime`, `toml_parser`, `toml_writer`, `winnow`) |
| `redb` | `5.0.0` | Pure-Rust CoW B+tree embedded KV store (`deskr.redb`) for boxes, snapshots, and `icon_cache_index` | `deskr-features` | Small (pure Rust, `0` C deps; `set_cache_size(512 KiB)`) | `MIT OR Apache-2.0` | Active | Selected in `ADR-0005`; ARM64/Linux cross-check safe |
| `proptest` | `1.12.0` (`default-features = false`, `std`) | Property-based domain invariant, spring/easing, and parser fuzz testing | `deskr-core`, `deskr-anim`, `deskr-features` (`[dev-dependencies]`) | `0 B` in release binary (`[dev-dependencies]`) | `MIT OR Apache-2.0` | Active | Added in M1.1; avoids `rusty-fork`/`tempfile` bloat |
| `criterion` | `0.8.2` (`default-features = false`, `cargo_bench_support`) | Micro-benchmarks for box layout, spring stepping, and scene building | `deskr-core`, `deskr-anim`, `deskr-ui-kit` (`[dev-dependencies]`) | `0 B` in release binary (`[dev-dependencies]`) | `Apache-2.0 OR MIT` | Active | Added in M1.1; avoids `plotters`/`rayon` bloat |
| `tracing` | `0.1.44` | Structured diagnostics and compile-time filtered logging | `deskr-platform-windows`, `deskr-features`, `deskr-host`, `deskr-center`, `deskr-guard`, `deskr-worker`, `deskr` | Small | `MIT` | Active | Zero allocations when filtered |
| `windows` | `0.62.2` | Win32 desktop-layer windows, `WINEVENT_OUTOFCONTEXT` hooks, shell icon extraction, OLE drag-and-drop, `WM_DROPFILES`, `IFileOpenDialog`, `Win32_UI_Input` (`RAWINPUT` `RIDEV_INPUTSINK`), `IDesktopWallpaper`, tray/hotkeys/autostart, process metrics/I/O, and Direct2D/DirectWrite/DirectComposition rendering | `deskr-platform-windows`, `deskr-render-d2d` (`cfg(windows)` dependencies and dev-dependencies) | Minimal (raw `windows-link` import thunks) | `MIT OR Apache-2.0` | Active | Strictly isolated to `deskr-platform-windows` and `deskr-render-d2d` (`cfg(windows)`); aligns on `syn v2.0.119` |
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
- **`syn` dual-version (`v2.0.119` and `v3.0.10`)**: `tracing-attributes`, `windows-implement`, `windows-interface`, and `zerocopy-derive` (from dev-only `criterion`) depend on `syn v2.0.119`, while `serde_derive` and `thiserror-impl` depend on `syn v3.0.10`. Both are compile-time proc-macro dependencies only (`0 B` runtime/binary impact) and emit a non-fatal duplicate notice in `cargo tree -d` / `cargo deny check` (`advisories ok, bans ok, licenses ok, sources ok`).
- **Excluded `fuzz/` package (`deskr-fuzz`)**: Lives outside `[workspace]` (`exclude = ["fuzz"]` in root `Cargo.toml`) so `libfuzzer-sys` (`(MIT OR Apache-2.0) AND NCSA`) is isolated to Linux/nightly `cargo-fuzz` runs without affecting `cargo deny check` or Windows MSVC `cargo test`.
