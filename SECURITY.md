# Security Policy

## Supported Versions

| Version | Supported |
|---|---|
| `1.0.x` | Yes |
| `< 1.0.0` | No |

---

## Security Architecture & Boundaries

`deskr` touches the Windows desktop environment and enforces strict security and isolation boundaries by design:

1. **Standard-User Execution Only**: Deskr never requests UAC administrator elevation (`mediumIL` / `asInvoker`), never installs kernel drivers, and never modifies Windows system files.
2. **Documented Shell Integration & Crash Isolation**:
   - Window observation uses out-of-context WinEvent notifications (`WINEVENT_OUTOFCONTEXT`) exclusively, enforced in CI by `cargo xtask lint-deps`.
   - Desktop Boxes run as uninjected standard-user desktop-layer windows.
   - Optional Windows 11 (`22621+`) Taskbar and Start Menu styling uses Microsoft's documented `InitializeXamlDiagnosticsEx` + `IVisualTreeService3` APIs with external declarative `profiles.json` selectors, `catch_unwind` COM boundaries, zero binary patching, and an automatic 30-second 2-crash circuit breaker that reverts immediately to `Initial Setting`.
3. **Memory Safety & Parser Fuzzing**:
   - `#![forbid(unsafe_code)]` is enforced on all 13 non-platform crates; `unsafe` is permitted only inside `deskr-platform-windows` and `deskr-render-d2d` with mandatory `// SAFETY:` documentation.
   - Untrusted inputs (`config.toml`, `motion.toml`, `.cur`/`.ani`, SVG cursors, `.deskrtheme` ZIP archives, RFC 5545 `.ics` calendars, widget manifests, and `release-manifest.toml`) enforce strict byte-size caps, path-traversal/zip-bomb guards, and dedicated `cargo-fuzz` + `proptest` fuzz targets (`fuzz/fuzz_targets/`).
4. **SID-Scoped Local IPC**: The `--host` named pipe (`\\.\pipe\deskr-<sid>-v1`) enforces `PIPE_REJECT_REMOTE_CLIENTS` and a current-user SID Discretionary ACL (`D:(A;;GA;;;{sid})`) with a `1 MiB` frame cap.
5. **Zero Telemetry & Store-Aware Signed Updates**:
   - Deskr makes zero network connections by default (`general.check_for_updates = false`).
   - On standalone installations, when the user explicitly opts in and checks for updates, Deskr fetches `release-manifest.toml` exclusively from allowlisted GitHub HTTPS hosts via OS `WinHTTP` (TLS 1.2/1.3), verifies the manifest's NIST P-256 ECDSA signature via Windows CNG (`BCryptVerifySignature`), stream-verifies the SHA-256 artifact digest (128 MiB cap), and performs a lock-safe, rollback-capable swap only after explicit user confirmation.
   - On Microsoft Store (MSIX) installations, self-updating is automatically disabled via `GetCurrentPackageFullName` so updates are handled natively by Microsoft Store.
6. **PII-Scrubbed Local Diagnostics**: Local logs (`%LOCALAPPDATA%\deskr\logs\deskr.log`) rotate locally (`5 x 2 MiB`) and diagnostic clipboard reports automatically redact `%USERPROFILE%` and `%USERNAME%` paths while omitting file/item names.

---

## Release Code Signing Guidance

To build Windows SmartScreen reputation without packers or heuristics triggers:

1. **Open-Source Signing**: Projects hosted on GitHub can apply to [SignPath Foundation](https://signpath.org/) for free Authenticode signing integrated directly into GitHub Actions, or sign with an OV/EV Authenticode certificate via Azure Trusted Signing / hardware token.
2. **Artifacts to Sign**:
   - Sign `deskr.exe` before staging `portable.zip` and the per-user installer:
     ```powershell
     signtool.exe sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 target\release\deskr.exe
     ```
   - Sign the generated per-user installer (`dist\deskr-1.0.0-windows-x64-setup.exe` or `.msi`) with `signtool.exe` before computing `SHA256SUMS.txt` and signing `release-manifest.toml` with the release ECDSA P-256 private key.

---

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities (such as IPC privilege escalation, parser memory corruption, arbitrary file write via `.deskrtheme` / cursor packs, or update signature bypass).

Instead, report vulnerabilities privately via **GitHub Private Vulnerability Reporting** (`Security` -> `Report a vulnerability` on the repository). Include:

- Affected version and OS build (`deskr --version`, `winver`)
- Minimal reproduction steps or proof-of-concept input file
- Expected vs. observed impact

We aim to acknowledge reports within **72 hours** and publish a coordinated fix and advisory once verified.
