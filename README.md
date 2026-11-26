# deskr

`deskr` is a free, ad-free, open-source Windows desktop customization suite written in Rust.

## Overview

`deskr` follows a four-mode single-executable architecture (`deskr.exe`):

- `--host`: Resident desktop host for desktop boxes, 4 core widgets (Clock, Calendar, Notes, Pomodoro), local wallpapers (`IDesktopWallpaper`), cursors, themes, tray icon, hotkeys, built-in feature modules, and per-user named-pipe IPC.
- `--center`: Control Center UI launched on demand and exiting when closed so memory returns to the OS.
- `--guard`: Minimal watchdog waiting on the host process handle (zero CPU) to restore journaled OS state if the host exits unexpectedly.
- `--worker`: Short-lived background worker for heavy one-off tasks (SVG-to-cursor rasterization, cached wallpaper pre-blur for box frosted glass).

Additional CLI command: `--restore-defaults`.

## Quickstart

1. Install the stable Rust toolchain (`rustup` with `rustfmt` and `clippy`).
2. Build and run the CLI help:

```powershell
cargo xtask run -- --help
```

If your working tree resides inside a OneDrive-synchronized folder on Windows, set `CARGO_TARGET_DIR` outside OneDrive before running Cargo commands:

```powershell
$env:CARGO_TARGET_DIR = "$env:LOCALAPPDATA\deskr-target"
cargo xtask run -- --help
```

## Development Checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask lint-deps
cargo test --workspace --locked
cargo deny check
```

## License

Licensed under either of:

- Apache License, Version 2.0 (`LICENSE-APACHE`)
- MIT License (`LICENSE-MIT`)

at your option.
