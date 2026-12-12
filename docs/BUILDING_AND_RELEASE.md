# Building, Packaging, and Releasing Deskr

This guide covers building Deskr from source, running verification suites, and staging standalone GitHub Release and Microsoft Store packages.

---

## 1. Prerequisites

| Tool | Requirement | Notes |
| --- | --- | --- |
| **OS** | Windows 10 22H2 or Windows 11 (`x64` / `ARM64`) | Required for full Win32/Direct2D/Tauri builds (OS-agnostic crates also check on Linux) |
| **Rust Toolchain** | Stable Rust via `rustup` | Automatically pinned via [`rust-toolchain.toml`](../rust-toolchain.toml) |
| **MSVC Build Tools** | Visual Studio Build Tools (`Desktop development with C++`) + Windows 10/11 SDK | Provides `link.exe`, `rc.exe`, `makeappx.exe`, `makepri.exe`, and `signtool.exe` |
| **Node.js** | Node.js 20+ and `npm` | Required only when building the Tauri 2 + Svelte 5 Control Center (`apps/center-ui`) |

> **OneDrive tip:** If your clone sits inside a OneDrive-synced folder, point `CARGO_TARGET_DIR` outside OneDrive to avoid PDB lock contention:
> ```powershell
> $env:CARGO_TARGET_DIR = "$env:USERPROFILE\.cache\deskr-target"
> ```

---

## 2. Build and Run from Source

### Core Engine (`deskr.exe`)
```powershell
cargo xtask run -- --help
cargo xtask run -- --host
cargo xtask run -- --center   # Pure-Rust Direct2D fallback UI
```

### Modern Control Center (`deskr-center.exe`, Tauri 2 + Svelte 5)
```powershell
Push-Location apps\center-ui
npm ci
npm run build
Pop-Location
cargo build --release --manifest-path apps\center-ui\src-tauri\Cargo.toml
```

### Windows 11 Companion Modules (`deskr_xaml_styler.dll` & `deskr_shell_menu.dll`)
```powershell
cargo build --release --manifest-path apps\xaml-styler\Cargo.toml
cargo build --release --manifest-path apps\shell-menu\Cargo.toml
```

Launching `deskr-center.exe` automatically starts `deskr.exe --host` in the background and connects over the per-user SID-scoped named pipe (`\\.\pipe\deskr-<sid>-v1`).

---

## 3. Verification & Test Suite

```powershell
# Formatting, workspace dependency/safety DAG lints, and Clippy
cargo fmt --all -- --check
cargo xtask lint-deps
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --manifest-path apps\center-ui\src-tauri\Cargo.toml -- -D warnings

# Rust unit, property, and integration tests
cargo test --workspace --locked
cargo test --manifest-path apps\xaml-styler\Cargo.toml --lib
cargo check --manifest-path apps\shell-menu\Cargo.toml

# Frontend typecheck and production bundle
Push-Location apps\center-ui
npm run check
npm run build
Pop-Location

# Supply-chain license/advisory checks and performance budgets
cargo deny check
cargo xtask perf-gate --ci
```

For the full 5-tier opaque-box E2E suite and manual multi-DPI/OS checklist, see [`QA.md`](QA.md) and [`tests/e2e/TEST_READY.md`](../tests/e2e/TEST_READY.md).

---

## 4. Packaging Standalone Releases (GitHub Releases)

Build the portable ZIP (`portable.flag` + external `assets/`), non-admin per-user installer, CycloneDX SBOM, `release-manifest.template.toml`, and `SHA256SUMS.txt`:

```powershell
cargo xtask package
```

Staged artifacts in `dist/` (gitignored):
- `deskr-<version>-windows-x64-portable.zip` — Extract anywhere; `portable.flag` keeps state under `./data/`.
- `deskr-<version>-windows-x64-setup.exe` (or `.msi` when WiX v4 CLI is installed) — Per-user `%LOCALAPPDATA%\Programs\deskr` installer; uninstall runs `--restore-defaults` and cleans startup entries automatically.
- `deskr-<version>-sbom.cdx.json` — CycloneDX software bill of materials.
- `release-manifest.template.toml` — Template manifest pre-populated with exact version, tag, GitHub download URL, and SHA-256 digest.
- `SHA256SUMS.txt` — Release checksums.

### Signing Standalone Auto-Updater Releases
1. Generate a production ECDSA NIST P-256 key pair offline (never store private `.pem` keys inside the repository).
2. Pin the 64-byte uncompressed public key `(X || Y)` hex string in `OFFICIAL_SIGNING_PUBKEY_P256_HEX` inside [`crates/core/src/update_manifest.rs`](../crates/core/src/update_manifest.rs).
3. Sign `dist/release-manifest.template.toml` into `release-manifest.toml` using your offline ECDSA P-256 private key and upload both `release-manifest.toml` and `deskr-<version>-windows-x64-portable.zip` to the GitHub Release.
4. Optionally Authenticode-sign executables and installers per [`SECURITY.md`](../SECURITY.md#release-code-signing-guidance).

---

## 5. Packaging for Microsoft Store (MSIX)

Deskr includes complete MSIX packaging automation (`scripts/package-msix.ps1` and `packaging/msix/AppxManifest.xml`):

```powershell
# Local self-signed test build
.\scripts\package-msix.ps1 -SelfSign

# Final unsigned Microsoft Partner Center upload build
.\scripts\package-msix.ps1 `
  -IdentityName "YOUR_PARTNER_CENTER_IDENTITY_NAME" `
  -Publisher "CN=YOUR_PARTNER_CENTER_PUBLISHER_GUID" `
  -PublisherDisplayName "Your Publisher Display Name" `
  -Version "1.0.0.0"
```

See [`MICROSOFT_STORE.md`](MICROSOFT_STORE.md) for the complete local sideloading, WACK validation, and Partner Center submission workflow.
