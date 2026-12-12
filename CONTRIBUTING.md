# Contributing to `deskr`

Thank you for contributing to `deskr`. This guide covers workspace setup, architectural rules, code quality checks, and pull request expectations.

---

## 1. Prerequisites & Fast Setup

1. **Operating System**: Windows 10 22H2 or Windows 11 (`x86_64` or `aarch64`) with the MSVC C++ build tools (`Desktop development with C++`).
2. **Rust Toolchain**: Install `rustup` (automatically selects the pinned toolchain from `rust-toolchain.toml` with `rustfmt` and `clippy`).
3. **OneDrive Note**: If your clone is inside a OneDrive-synced folder, point `CARGO_TARGET_DIR` outside OneDrive to avoid `link.exe` PDB file-lock errors:
   ```powershell
   $env:CARGO_TARGET_DIR = "$env:USERPROFILE\.cache\deskr-target"
   ```
4. **Build and Run**:
   ```powershell
   cargo xtask run -- --help
   cargo xtask run -- --center
   ```

---

## 2. Architectural & Safety Rules (Enforced by CI)

Every pull request must pass `cargo xtask lint-deps`, which mechanically enforces:

- **Strict Crate DAG**:
  `app` -> `{host, center, guard, worker}` -> `features` -> `{core, anim, ui-kit, platform, ipc}`, with `platform-windows` and `render-d2d` implementing the OS and rendering traits.
- **Unsafe & Win32 Isolation**:
  - Every crate outside `deskr-platform-windows` and `deskr-render-d2d` must declare `#![forbid(unsafe_code)]` and must never import `windows`, `windows-sys`, or Win32/COM types.
  - Every `unsafe` block or `unsafe fn` in `deskr-platform-windows` or `deskr-render-d2d` must have an adjacent `// SAFETY:` comment on the immediately preceding line explaining why its invariants hold.
- **Zero Injection / Standard-User Only**:
  - Never require administrator privileges, kernel drivers, DLL injection, or patching of system binaries.
  - Any `SetWinEventHook` call must specify `WINEVENT_OUTOFCONTEXT`.
- **Module & Function Size Limits**:
  - At most `400` lines per `.rs` file and at most `60` lines per Rust function. Split growing modules by responsibility.
- **Error Handling & Style**:
  - Use `thiserror` in library crates and `anyhow` only in binary crates (`crates/app`, `xtask`).
  - `unwrap()` and `expect()` are denied by Clippy outside test modules.
  - Zero emojis anywhere in code, UI strings, comments, or documentation; zero exclamation marks in `locales/*.toml`.
  - Whenever adding or modifying UI strings, update both `locales/en.toml` and `locales/ar.toml` and verify Arabic RTL layout mirroring.

---

## 3. Dependencies & Licensing

- `deskr` is dual-licensed under `MIT OR Apache-2.0`.
- New Rust crates require strong justification (prefer Windows OS APIs such as WIC, DirectWrite, Direct2D, `IDesktopWallpaper`, `WinHTTP`, and Windows CNG over heavy third-party crates), must pass `cargo deny check`, and must be recorded in `docs/DEPENDENCIES.md`.
- Visual assets under `assets/` must use clear permissive open-source licenses (`MIT`, `CC0-1.0`, or `CC-BY-4.0`) with full provenance recorded in `assets/THIRD_PARTY_ASSETS.md` and `docs/ASSETS.md`.

---

## 4. Pre-PR Verification Checklist

Before opening a pull request, run:

```powershell
cargo fmt --all -- --check
cargo xtask lint-deps
cargo clippy --locked --workspace --all-targets -- -D warnings
$env:RUSTDOCFLAGS = "-D warnings"; cargo doc --workspace --no-deps --locked
cargo deny check
cargo test --workspace --locked
cargo xtask perf-gate --ci
```

Use [Conventional Commits](https://www.conventionalcommits.org/) (`feat(center): ...`, `fix(host): ...`, `docs(qa): ...`) and keep commits focused.
