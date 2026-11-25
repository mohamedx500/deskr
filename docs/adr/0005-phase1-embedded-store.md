# ADR-0005: Phase 1 Embedded Store (`redb`)

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 1 Persistence & Recovery (`prompt.md` §4, §7, §8; `PROJECT.md` #8)

## Context

`deskr` requires an embedded transactional store for desktop boxes, tabs, file-ID item references, named and automatic pre-destructive snapshots, and a bounded LRU icon-cache index (`icon_cache_index`). The store must satisfy strict workspace and runtime constraints:

1. **Cross-target & Zero-C-Toolchain CI (`R7`)**: `.github/workflows/ci.yml` checks `deskr-features` on `windows-x64`, `windows-arm64` (without ARM64 MSVC C++ build tools), and `linux-agnostic` (`cargo check` and `cargo test` on `ubuntu-latest`).
2. **Licensing (`deny.toml`)**: Only `MIT`, `Apache-2.0`, and `Unicode-3.0` licenses are permitted.
3. **Safety Boundary (`lint-deps`)**: `deskr-features` enforces `#![forbid(unsafe_code)]`, and `deskr-guard` / `deskr-core` must remain decoupled from the embedded KV crate so `--guard` stays minimal.
4. **Performance & Idle Budgets (`prompt.md` §2)**: Idle CPU `0.0%`, `<= 1` wakeup/s, private working set `<= 30 MB` boxes-only, `0` idle disk writes except debounced saves (`<= 1 per 10s`), and stripped `deskr.exe <= 12 MB`.
5. **Reliability & Portability (`prompt.md` §4, §8)**: Atomic commits, last-known-good (`.bak`) backup and corrupt-primary quarantine recovery, versioned schema migrations, and `portable.flag` beside `deskr.exe` redirecting all state, config, cache, and logs under `<exe_dir>/data/`.

## Decision

Adopt **`redb` (`5.0.0`, `MIT OR Apache-2.0`)** inside `deskr-features` (`deskr.redb`) with the following design:

1. **Bounded Memory Cache**: Open every `redb::Database` instance with `.set_cache_size(512 * 1024)` (512 KiB) rather than `redb`'s 1 GiB default cache limit, ensuring predictable working-set residency.
2. **Tables & Encoding**: Store versioned `serde_json`-encoded records in typed `redb` tables:
   - `schema_meta` (`&str -> &[u8]`): stores `schema_version` (`u32`) and store metadata.
   - `boxes` (`&str -> &[u8]`): stores the serialized `WorkspaceState` (`"workspace_state"`) and per-box records.
   - `snapshots` (`u64 -> &[u8]`): stores `SnapshotRecord` entries keyed by `SnapshotId`.
   - `icon_cache_index` (`&str -> &[u8]`): stores bounded on-disk icon cache metadata entries keyed by canonical `(IconSourceKey, target_px, kind)`.
3. **Last-Known-Good (`.bak`) Backup & Quarantine Recovery**:
   - Before schema migrations and on clean checkpoints / flushes, write an atomic `.bak` sibling (`deskr.redb.bak`) via temp-file + `sync_all()` + atomic rename.
   - On open, verify `schema_meta` and primary tables. If `Database::open` or integrity validation fails, quarantine the corrupt primary to `deskr.redb.corrupt.<suffix>`, restore `deskr.redb` from `deskr.redb.bak` atomically, and reopen cleanly.
4. **Versioned Migrations**: `store_migrations.rs` manages forward schema upgrades (`v0` -> `v1`), creates a pre-migration `.bak`, and fails cleanly with an explicit unsupported-version error if a newer schema version is encountered.
5. **Debounced Persistence (`>= 10s`)**: `DebouncedPersistence` coalesces dirty workspace mutations so automatic writes occur at most once every `persistence_debounce_secs` (`>= 10` seconds), with immediate `flush_now()` before destructive snapshots or clean shutdown.
6. **Unified Path Resolution (`StoragePaths`) & `StateJournal` Separation**: `deskr_core::paths::StoragePaths::resolve` routes `config.toml`, `motion.toml`, `deskr.redb`, `journal.json`, `icon_cache/`, and `logs/` under `<exe_dir>/data/` whenever `<exe_dir>/portable.flag` is present, or `%LOCALAPPDATA%\deskr\` otherwise. `StateJournal` (`journal.json`) stays in `deskr-core` so `--guard` does not link `redb`.

## Alternatives Considered

- **`rusqlite` (`bundled`)**: Compiles `sqlite3.c` via `cc` in `build.rs`, which fails `windows-arm64` cross-checks without ARM64 MSVC C++ build tools and adds ~0.6–1.2 MB to the stripped executable.
- **`rusqlite` (`winsqlite3`)**: Dynamic Windows system library; breaks `linux-agnostic` `cargo check` / `cargo test` in CI.
- **`fjall`**: LSM-tree architecture adds background compaction/dependency weight tuned for gigabyte write workloads rather than small desktop metadata and bounded LRU indices.
- **`sled`**: Still pre-release (`1.0.0-alpha.*`).

## Consequences

- `redb` uses an exclusive writer lock per database file; `--host` owns read-write access to `deskr.redb`, while `--center` and CLI commands communicate mutations through `deskr-ipc` (`\\.\pipe\deskr-<sid>-v1`).
- `deskr-features` preserves `#![forbid(unsafe_code)]`, zero C/C++ build scripts, and full Linux/ARM64 cross-check compatibility.
