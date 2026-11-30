# deskr

`deskr` (`v1.0.0`) is a free, ad-free, open-source desktop customization suite for Windows 10 22H2 and Windows 11 written in Rust (`Direct2D` + `DirectWrite` + `DirectComposition`). It runs entirely as a standard user with **0.0% idle CPU/GPU**, **zero process injection**, **zero telemetry**, and transactional OS restoration on exit, crash, or uninstall.

![deskr Control Center Preview](docs/screenshots/deskr_overview.gif)

---

## Key Capabilities (`v1.0`)

- **Animated Tabbed Desktop Boxes**:
  - Empty-by-default Boxes (`Box -> Tabs -> Items`) with manual OLE drag-and-drop (files, folders, `.lnk`/`.url` shortcuts), live Folder Portals (`ReadDirectoryChangesW`), and Rule-based tabs.
  - 9 sort modes, instant in-box filtering, unbounded smooth scrolling with interactive scrollbar scrubbing, snap-to-grid/edges/boxes, Freeze, per-monitor topology layouts, named & pre-destructive snapshots, native Explorer `IContextMenu` integration, and cached `--worker` WIC pre-blurred frosted glass.
  - **Surface-Verified Desktop Icon Safety**: Native Windows desktop icons remain visible by default and are never hidden unless replacement Box surfaces have been created, shown, and rendered cleanly.
- **Preview-Before-Apply Control Center (`deskr --center`)**:
  - On-demand `WS_OVERLAPPEDWINDOW` UI that exits completely on close so zero UI memory stays resident.
  - **Cursors**: Live Multi-Role Preview Stage (`Arrow`, `Hand`, `IBeam`, `Wait`, `Crosshair`, `SizeNwse` across Light and Dark pads) backed by `9+` ready-made themes (`deskr_vector` SVG pack + `8` `MIT` 17-role `.cur`/`.ani` packs), per-role overrides, opt-in click-ripple/spotlight overlays, and one-click Windows default restore.
  - **Wallpapers**: WIC-decoded preview stage + Day/Night pairing + `17` bundled `CC0-1.0` wallpapers + local slideshow via documented `IDesktopWallpaper` (`0` resident image RAM/GPU) with 6 mandatory auto-pause rules (fullscreen games, covered desktop, battery saver, lock/sleep, RDP, user idle).
  - **Themes**: Miniature desktop composition preview stage, `9+` presets, `.deskrtheme` ZIP import/export, one-click apply/revert, and selective user-mode taskbar/desktop tweaks.
- **4 Single-Process Core Widgets**:
  - **Clock** (digital, analog skins, world clocks; minute-aligned wakeups unless seconds are shown), **Date & Calendar** (RFC 5545 `.ics` agenda import), **Notes**, and **Pomodoro/Timer**, rendered inside `--host` (`~15.6 MB` total PWS with 3 Boxes + 4 Widgets active).
- **Accessibility, Localization & Safety**:
  - Full keyboard navigation, Win32 UI Automation (`IRawElementProviderSimple` on `WM_GETOBJECT`), WCAG `>= 4.5:1` contrast, Per-Monitor DPI v2 (`100%`–`200%+`), OS High Contrast / Reduce Motion / Text Scale support, and full **English (`en` LTR)** + **Arabic (`ar` RTL)** mirroring.
  - Zero-CPU `--guard` watchdog, Safe Mode (`3` crashes in `5` minutes), `--restore-defaults`, and opt-in `WinHTTP` + Windows CNG ECDSA P-256 signed GitHub release checks (`false` by default).

| Cursor Live Preview (`en` Dark) | Themes & RTL Mirroring (`ar` Dark) | Core Widgets Catalog (`en` Light) |
|---|---|---|
| ![Cursors](docs/screenshots/center_cursors_preview.png) | ![Arabic RTL](docs/screenshots/center_themes_ar_rtl.png) | ![Widgets](docs/screenshots/center_widgets_light.png) |

---

## Single-Binary Four-Mode Architecture

`deskr.exe` (`~3.9 MB` stripped, external `assets/` directory) operates in four modes:

1. `deskr.exe --host` — Event-driven resident host (Boxes, 4 Core Widgets, `IDesktopWallpaper` coordinator, cursors, tray, hotkeys, SID-ACL named pipe IPC).
2. `deskr.exe --center` — On-demand Control Center UI (exits on window close).
3. `deskr.exe --guard` — Zero-CPU process-handle watchdog restoring `journal.json` if `--host` terminates abnormally.
4. `deskr.exe --worker` — Short-lived helper for one-off SVG cursor rasterization and WIC wallpaper pre-blur jobs.

Additional CLI commands: `deskr.exe --restore-defaults`, `deskr.exe --shutdown`.

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), [`docs/DESIGN.md`](docs/DESIGN.md), and [`docs/QA.md`](docs/QA.md) for detailed technical specifications.

---

## Quickstart (Build & Run from Source)

1. Install the stable Rust toolchain (`rustup`, automatically pinned via [`rust-toolchain.toml`](rust-toolchain.toml)).
2. *(Optional — OneDrive folders)* Point `CARGO_TARGET_DIR` outside OneDrive to prevent PDB lock contention:
   ```powershell
   $env:CARGO_TARGET_DIR = "$env:USERPROFILE\.cache\deskr-target"
   ```
3. Run `deskr` via `xtask`:
   ```powershell
   cargo xtask run -- --help
   cargo xtask run -- --host
   cargo xtask run -- --center
   ```

---

## Packaging & Installation

Build the release `portable.zip` (with `portable.flag` and external `assets/`), non-admin per-user installer, CycloneDX SBOM, and `SHA256SUMS.txt`:

```powershell
cargo xtask package
```

Artifacts are written to `dist/`:
- `deskr-1.0.0-windows-x64-portable.zip` — Extract anywhere; `portable.flag` keeps all data under `./data/`.
- `deskr-1.0.0-windows-x64-setup.exe` (or `.msi` when WiX v4 CLI is installed) — Standard-user `%LOCALAPPDATA%\Programs\deskr` installer; uninstall automatically runs `--restore-defaults`.
- `packaging/winget/` — Windows Package Manager (`winget`) v1.6.0 manifests (`Scope: user`).
- Authenticode release signing instructions (including SignPath Foundation for open-source releases) are documented in [`SECURITY.md`](SECURITY.md).

---

## Open-Source Asset Library & Attribution

`deskr` ships a curated, permissively licensed asset library in [`assets/`](assets) separate from `deskr.exe`:
- **Cursor Themes (`MIT`)**: `Posy's Improved Cursors` (Michiel Brink / Posy) and `Capitaine Cursors` (Keefer Rourke) across 8 complete 17-role `.cur`/`.ani` themes, alongside `deskr`'s original `deskr_vector` SVG pack.
- **Wallpaper Collection (`CC0-1.0`)**: 17 curated `CC0-1.0` wallpapers with Day/Night pairs.

Full upstream URLs, copyright notices, and license texts are preserved in [`assets/THIRD_PARTY_ASSETS.md`](assets/THIRD_PARTY_ASSETS.md) and [`ASSETS.md`](ASSETS.md).

---

## Verification & Benchmarks

```powershell
cargo fmt --all -- --check
cargo xtask lint-deps
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo deny check
cargo xtask perf-gate
```

---

## Contributing, Security & License

- Contribution guidelines: [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`docs/GOOD_FIRST_ISSUES.md`](docs/GOOD_FIRST_ISSUES.md)
- Code of Conduct: [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)
- Security policy & vulnerability reporting: [`SECURITY.md`](SECURITY.md)
- Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE) at your option.
