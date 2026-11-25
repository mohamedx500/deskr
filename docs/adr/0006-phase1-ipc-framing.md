# ADR-0006: Phase 1 Per-User IPC Framing (`\\.\pipe\deskr-<sid>-v1`)

- **Status**: Accepted
- **Date**: 2026-11-24
- **Scope**: Phase 1 Process Communication (`prompt.md` §4, §8; `PROJECT.md` Interface Contracts)

## Context

`deskr` runs as a four-mode single binary (`--host`, `--center`, `--guard`, `--worker`) plus CLI commands (`--restore-defaults`, `ext ...`). `--host` owns desktop state, boxes, `deskr.redb`, and OS integration, while `--center` and CLI commands inspect diagnostics, query/mutate boxes, manage snapshots, reload configuration, and trigger shutdown or default restoration over a per-user named pipe (`\\.\pipe\deskr-<sid>-v1`).

Windows named pipes in byte mode do not preserve message boundaries across arbitrary `ReadFile` calls, so `deskr-ipc` needs an explicit wire framing format, bounded frame size, request/response correlation, and strict per-user access control.

## Decision

Adopt **length-prefixed UTF-8 JSON framing** in `deskr-ipc` (`#![forbid(unsafe_code)]`):

1. **Endpoint & Per-User Security**:
   - Pipe name: `\\.\pipe\deskr-<sid>-v1` generated via `deskr_core::brand::pipe_name(sid, PROTOCOL_VERSION)`.
   - Win32 server creation (`deskr-platform-windows`) uses `PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_REJECT_REMOTE_CLIENTS` with an explicit SDDL DACL `"D:(A;;GA;;;<USER_SID>)"` so only the current user SID on the local machine can connect.
2. **Wire Frame Format**:
   - `[length: u32 little-endian][UTF-8 JSON IpcEnvelope]`
   - `MAX_FRAME_BYTES: u32 = 1_048_576` (1 MiB). Both `encode_wire_frame` / `write_frame` and `decode_wire_frame` / `read_frame` reject zero-length frames and frames exceeding `MAX_FRAME_BYTES` before allocating.
3. **Envelope & Correlation**:
   - `IpcEnvelope { version: u32, request_id: u64, payload: IpcPayload }`
   - `IpcPayload`: `Request(IpcRequest) | Response(IpcResponse) | Event(IpcEvent)`.
   - `version != PROTOCOL_VERSION` returns `IpcError::VersionMismatch(version)`.
4. **Handshake & Phase 1 Message Surface**:
   - Handshake: `IpcRequest::Hello { client_version, min_supported_version, client_mode, pid }` -> `IpcResponse::Welcome { server_version, host_pid, safe_mode }`.
   - Commands: `Ping`/`Pong`, `GetHostStatus`, `GetDiagnostics`, `ListBoxes`, `CreateBox`, `UpdateBoxLayout`, `DeleteBox`, `CleanupMissingItems`, `CreateSnapshot`, `ListSnapshots`, `RestoreSnapshot`, `ReloadConfig`, `SetDesktopIconsVisible`, `SetAutostart`, `RestoreDefaults`, `Shutdown`.
   - Events: `IpcEvent::{ConfigReloaded, WorkspaceChanged, SafeModeEntered}`.

## Alternatives Considered

- **Newline-delimited JSON**: Simpler for raw text streams, but requires scanning buffers for delimiters and offers weaker upfront memory bounds than a 4-byte length prefix validated against `MAX_FRAME_BYTES`.
- **Binary framing (`postcard` / `bincode`)**: Adds another wire dependency and complicates cross-version inspection in diagnostics, whereas `serde_json` is already in `Cargo.lock` (`0` new crates) and serializes control frames in microseconds.

## Consequences

- `encode_wire_frame`, `decode_wire_frame`, `write_frame`, and `read_frame` work identically over `std::io::Cursor` in platform-agnostic unit tests and over Win32 named pipes in `--host`/`--center`/CLI.
- Binary framing remains easy to introduce in a future `v2` pipe protocol (`PROTOCOL_VERSION = 2`) if profiling ever identifies IPC throughput as a bottleneck.
