# Deskr Quality Assurance & Verification Matrix (`v1.0.0`)

This document defines the automated release gates and the manual multi-OS, multi-DPI, and lifecycle QA matrix required before tagging a Deskr release.

---

## 1. Automated Verification Gates (Mandatory on Every Release)

Run from a PowerShell session with `CARGO_TARGET_DIR` outside OneDrive:

```powershell
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.cache\deskr-target"

# 1. Formatting, crate DAG / safety / size governance, lints, docs, and supply-chain licenses
cargo fmt --all -- --check
cargo xtask lint-deps
cargo clippy --locked --workspace --all-targets -- -D warnings
$env:RUSTDOCFLAGS = "-D warnings"; cargo doc --workspace --no-deps --locked
cargo deny check

# 2. Cross-platform Linux check across all 9 OS-agnostic crates
cargo check --target x86_64-unknown-linux-gnu `
  -p deskr-core -p deskr-anim -p deskr-ui-kit -p deskr-platform `
  -p deskr-platform-linux -p deskr-ipc -p deskr-features -p deskr-center -p deskr-worker --locked

# 3. Full unit, proptest, parser fuzzing, UIA, multi-DPI WARP golden, and compiled-binary E2E suites
cargo test --workspace --locked

# 4. Companion Windows 11 modules & Tauri Control Center
cargo test --manifest-path apps\xaml-styler\Cargo.toml --lib
cargo check --manifest-path apps\shell-menu\Cargo.toml
cargo clippy --manifest-path apps\center-ui\src-tauri\Cargo.toml -- -D warnings
Push-Location apps\center-ui; npm run check; npm run build; Pop-Location

# 5. Criterion microbenchmarks & end-to-end isolated demo
cargo bench -p deskr-core --bench layout_bench -- --quick
cargo bench -p deskr-anim --bench anim_bench -- --quick
cargo bench -p deskr-ui-kit --bench scene_bench -- --quick
powershell -ExecutionPolicy Bypass -File scripts\demo-phase-3.ps1

# 6. Release performance budgets (standard + 10-minute idle soak) & packaging smoke tests
cargo xtask perf-gate --ci
cargo xtask perf-gate
cargo xtask perf-gate --soak
cargo xtask package
.\scripts\package-msix.ps1 -SkipBuild
```

---

## 2. Hard Release Budgets

| Metric | Budget | Enforcement Harness |
|---|---|---|
| Stripped `deskr.exe` binary size | `<= 12.0 MB` (`<= 11.44 MiB`) | `cargo xtask perf-gate` (`MAX_BINARY_BYTES`) |
| Cold / Warm first-box visible latency | `<= 1000 ms` cold / `<= 500 ms` warm | `s6_spike --mode launch-probe` |
| Idle CPU (`3` boxes, `60` icons, settled) | `0.0%` (`<= 0.05%`) | `s6_spike --mode idle-3box` (`5s` & `600s --soak`) |
| Idle wakeups | `<= 1.0 wakeup/s` average | `MsgWaitForMultipleObjectsEx` + PDH thread switches |
| Idle GPU | `0%` (`<= 0.05%`) | PDH `\GPU Engine(*)\Utilization Percentage` |
| Idle disk writes | `0` write ops (debounced `>= 10s` after edits) | `GetProcessIoCounters` |
| Private Working Set (boxes-only) | `<= 30.0 MB` | `idle_3box` & `box_1000` (`GetProcessMemoryInfo`) |
| Private Working Set (`3` boxes + `4` core widgets) | `<= 50.0 MB` (`<= 80.0 MB` hard ceiling) | `s6_spike --mode widgets-4core` |
| 144 Hz animation CPU frame time | `p95 <= 2.0 ms` | `idle_3box`, `box_1000`, `widgets_4core` |
| Network activity by default | `0` sockets/requests (`check_for_updates = false`) | `update_cng` & code-level `WinHTTP` opt-in gate |

---

## 3. Manual & VM System Matrix

| Dimension | Configurations to Verify | Expected Behavior |
|---|---|---|
| **OS Version & Arch** | Windows 10 22H2 (`x64`), Windows 11 24H2/26H2 (`x64` & `ARM64`) | Detects `Win10SplitWorkerW`, `ClassicProgman`, or `Win11RaisedProgman` at runtime; zero hardcoded `HWND` hierarchy assumptions |
| **Single-Monitor DPI** | `100%` (`96`), `125%` (`120`), `150%` (`144`), `200%` (`192`) | Crisp DirectWrite grayscale AA text, crisp shell icons, scaled corner radii, zero clipped buttons or overlapping labels |
| **Mixed-DPI Dual Monitor** | Primary `150%` (`2560x1440`) + Secondary `100%` (`1920x1080`) | Dragging a Box or Control Center across monitors handles `WM_DPICHANGED`, rescales DirectComposition surface & icons without blur |
| **Dock / Undock Topology** | Laptop undocked (`1` display) <-> docked (`2`–`3` displays) | `WM_DISPLAYCHANGE` resolves `MonitorTopologyKey` and restores per-topology Box placements without off-screen orphaned Boxes |
| **Color Modes & High Contrast** | Windows Light, Windows Dark, Contrast Themes (`Aquatic`, `Desert`, `Dusk`, `Night Sky`) | Immediate `WM_SETTINGCHANGE` palette update; WCAG `>= 4.5:1` text contrast across all Box, Widget, and Control Center views |
| **OS Motion & Transparency** | Settings -> Accessibility -> Visual effects (`Animation effects` Off, `Transparency effects` Off) | Springs switch to instant/cross-fade (`ReduceMotionMode`); translucent surfaces switch to opaque solid backgrounds |
| **Text Scale (`100%`–`225%`)** | Settings -> Accessibility -> Text size (`150%`, `200%`) | `FlowRow` and dynamic scroll containers expand cleanly with zero text-over-button overlap |
| **Localization & RTL** | English (`en` LTR) <-> Arabic (`ar` RTL) | Live switch in Control Center mirrors nav rail, box header buttons, tab strips, list columns, scrollbars, and BiDi text layout |
| **Keyboard & Screen Reader** | Keyboard-only (`Tab`, `Shift+Tab`, `Arrows`, `PageUp/Down`, `Enter`, `Space`, `F2`, `/`, `Esc`) + Windows Narrator | Visible focus ring, automatic scroll-into-view, and accurate `IRawElementProviderSimple` names/roles (`Desktop Box`, `Desktop Widget`, `Control Center`) |
| **`Win+D` & Task View** | Press `Win+D` twice; open `Win+Tab`; switch Virtual Desktops (`Ctrl+Win+Left/Right`) | Desktop Boxes and Core Widgets remain pinned to desktop layer, absent from `Alt+Tab` and taskbar, never minimized by `Win+D` |
| **Explorer Restart** | `Stop-Process -Name explorer -Force` while `--host` runs | `TaskbarCreated` message re-detects new `Progman`/`SHELLDLL_DefView`, re-attaches Boxes/Widgets, re-registers tray icon, preserves icon safety |
| **Sleep / Resume / Lock / RDP** | System sleep (`S0ix`/`S3`), `Win+L` lock, UAC prompt, Remote Desktop connect | Debounced state flushes before suspend; wallpaper slideshow & timers pause at `0%` CPU while locked/remote and resume cleanly on unlock |
| **Fullscreen Game Auto-Pause** | Launch borderless or exclusive fullscreen Direct3D/Vulkan application | `WallpaperPauseProbe` detects fullscreen coverage and pauses slideshow/animations at `0.0%` CPU and `0%` GPU |
| **Desktop Icon Safety & Crash Recovery** | Normal exit, `Stop-Process -Id <host_pid> -Force` (`--guard` active), `3` rapid crashes (`Safe Mode`), `--restore-defaults`, and per-user uninstall | Native desktop icons, user wallpaper, user cursor scheme, taskbar alignment, and autostart restore `100%` to pre-`deskr` OS state |
