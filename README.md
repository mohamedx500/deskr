# Deskr

**Desktop Organization & Windows 11 Styling**

Deskr (`v1.0.0`) is a free, open-source desktop organization and Windows 11 styling suite built with a lightweight Rust + Win32 (`Direct2D` / `DirectComposition`) background engine paired with an ephemeral Tauri 2 + Svelte 5 Control Center.

It organizes desktop clutter into animated tabbed Desktop Boxes, brings live Taskbar and Start Menu styling to Windows 11, and runs strictly as a standard user with **0.0% idle CPU/GPU**, **zero telemetry**, and transactional OS restoration on exit, crash, or uninstall.

![Deskr Control Center Preview](docs/screenshots/deskr_overview.gif)

---

## Key Capabilities

| Area | Highlights |
| --- | --- |
| **Desktop Boxes** | Animated tabbed containers (`Box -> Tabs -> Items`) with bidirectional OLE drag-and-drop, Folder Portals, rule-based routing, auto-rollup on hover/leave, instant filtering, 9 sort modes, per-monitor topology layouts, and named snapshots. |
| **Instant Hide / Show** | Double-click empty desktop space to cleanly hide all Desktop Boxes and desktop elements; double-click again to restore their exact positions, Z-order, and styling without disrupting active Taskbar or Start Menu themes. |
| **Windows 11 Taskbar & Start Menu Styling** | Live theme switching (`14` Taskbar presets and `13` Start Menu presets), real-time Opacity & Tint customization, and Start Menu folder morph choreography on Windows 11 `22H2–26H2+` with CFR profile auto-fallback and a 30-second 2-crash safety circuit breaker. |
| **Native Windows 11 Context Menu** | Top-level **Deskr** desktop submenu built on `IExplorerCommand` (`deskr_shell_menu.dll`), registered natively in MSIX Store installs and via Sparse MSIX / `HKCU` fallback in standalone builds. |
| **Wallpapers, Cursors & Core Widgets** | Curated 4K static and Media Foundation live wallpapers (with automatic fullscreen/battery/lock/RDP pause), 12 open-source 17-role cursor packs, and 4 single-process desktop widgets (Clock, Calendar/ICS, Notes, Pomodoro). |
| **Lightweight Dual-Layer Architecture** | `deskr.exe --host` stays resident at `0.0%` idle CPU/GPU using event-driven Win32 waits. Launching `deskr-center.exe` automatically starts the engine in the background and exits completely when closed so zero UI memory stays resident. Includes full English (LTR) and Arabic (RTL) localization and Windows Startup / Task Manager sync. |

---

## Privacy & Safety by Design

- **100% Local & Zero Telemetry:** No accounts, no analytics, no ads, and zero background network activity by default.
- **No Admin / UAC Elevation Required:** Runs strictly at standard-user `mediumIL` (`asInvoker`) with zero kernel drivers and zero system file patching.
- **Crash-Safe OS Restoration:** A zero-CPU `--guard` watchdog monitors `--host` and restores native Windows desktop icons, wallpaper, cursors, shell styling, and startup state on exit, abnormal crash, Safe Mode (`3` crashes in `5` minutes), `deskr --restore-defaults`, or uninstall.
- **Store-Aware Signed Auto-Updates:** Standalone builds offer opt-in in-app updates verified with Windows CNG ECDSA P-256 signatures and streaming SHA-256 checks over allowlisted GitHub HTTPS hosts. Microsoft Store builds automatically disable self-updating and delegate updates natively to the Store.
- **Broad Windows Compatibility:** Supports Windows 10 (`2004–22H2`) and Windows 11 (`21H2–26H2+`), degrading gracefully on builds where Win11 XAML shell styling is unavailable. See [`docs/WINDOWS_COMPATIBILITY.md`](docs/WINDOWS_COMPATIBILITY.md).

---

## Installation

### Microsoft Store (Recommended)
Install **Deskr** from the Microsoft Store for automatic updates, clean container uninstall, native Windows 11 right-click menu integration, and Task Manager Startup Apps sync.

*(Building or testing an MSIX package locally? See [`docs/MICROSOFT_STORE.md`](docs/MICROSOFT_STORE.md).)*

### GitHub Releases (Standalone)
Download the latest release from [GitHub Releases](https://github.com/mohamedx500/deskr/releases):

- **Per-User Installer (`deskr-1.0.0-windows-x64-setup.exe` / `.msi`)** — Installs to `%LOCALAPPDATA%\Programs\deskr` without administrator rights. Uninstalling automatically restores default Windows state.
- **Portable Archive (`deskr-1.0.0-windows-x64-portable.zip`)** — Extract anywhere and run `deskr-center.exe`; the bundled `portable.flag` keeps all settings and state inside `./data/`.

---

## Build from Source

Prerequisites: Windows 10/11, stable Rust (`rustup`, pinned via [`rust-toolchain.toml`](rust-toolchain.toml)), MSVC C++ Build Tools + Windows SDK, and Node.js 20+ (for the Tauri Control Center).

```powershell
# Run the core Rust engine
cargo xtask run -- --host

# Build the Tauri 2 + Svelte 5 Control Center
Push-Location apps\center-ui; npm ci; npm run build; Pop-Location
cargo build --release --manifest-path apps\center-ui\src-tauri\Cargo.toml

# Package standalone portable ZIP, per-user installer, SBOM, and checksums
cargo xtask package

# Build Microsoft Store MSIX package
.\scripts\package-msix.ps1
```

---

## Documentation

All technical, build, compatibility, and release guides live in [`docs/`](docs/README.md):

- [Documentation Index](docs/README.md)
- [Building, Packaging & Releasing](docs/BUILDING_AND_RELEASE.md)
- [Microsoft Store MSIX & Submission Guide](docs/MICROSOFT_STORE.md)
- [Windows Version & Update Compatibility Matrix](docs/WINDOWS_COMPATIBILITY.md)
- [Architecture & Crate Boundaries](docs/ARCHITECTURE.md)
- [Design System & Motion Spec](docs/DESIGN.md)
- [QA & Verification Matrix](docs/QA.md)
- [Asset Provenance Ledger](docs/ASSETS.md) · [Security Policy](SECURITY.md) · [Contributing](CONTRIBUTING.md)

---

## License

Deskr's source code is dual-licensed under **MIT** ([`LICENSE-MIT`](LICENSE-MIT)) or **Apache-2.0** ([`LICENSE-APACHE`](LICENSE-APACHE)) at your option.

Bundled open-source wallpapers, live wallpapers, and cursor packs live externally under [`assets/`](assets) with full provenance and upstream licenses preserved in [`docs/ASSETS.md`](docs/ASSETS.md) and [`assets/THIRD_PARTY_ASSETS.md`](assets/THIRD_PARTY_ASSETS.md).

---

## Support Deskr

Deskr is free, open-source, and ad-free. If it makes your Windows desktop cleaner and faster, you can support ongoing development here:

- **Patreon:** [https://www.patreon.com/c/deskr](https://www.patreon.com/c/deskr)

<details>
<summary><strong>Cryptocurrency Donations</strong></summary>

| Network | Address |
| --- | --- |
| **BTC** | `bc1qulmc5r7lzne86ap897qm5f3c7pu08r7t4hzg3t` |
| **ETH** | `0x10A4eA5a09b4eD651a172b029971a84B6A2AB716` |
| **SOL** | `9cJBuZ8TYmAB8T5Bxsr8Avugt4V7m8GYBNB5q9g3uGVy` |
| **TON** | `UQBK5q4Nur1wzgkMM62B4VvUtA05VBiowxlArD2D8hYZnR-W` |
| **TRON (TRX)** | `TN12vsYC5kCj3k5G7b93uGr3VVRGhn31JG` |
| **Arbitrum (ARB)** | `0x10A4eA5a09b4eD651a172b029971a84B6A2AB716` |
| **Base** | `0x10A4eA5a09b4eD651a172b029971a84B6A2AB716` |
| **BNB Chain (BNB)** | `0x10A4eA5a09b4eD651a172b029971a84B6A2AB716` |
| **Aptos (APT)** | `0x0472604f2107713c5c1e3b267c68bb7b2ff515506eda21b08d7097c3a0582de3` |

</details>
