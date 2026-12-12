# Windows Version & Update Compatibility Matrix

This document summarizes the Windows version compatibility audit, runtime hardening measures, and OS-level boundaries for **Deskr** across Windows 10, Windows 11 builds, and future cumulative updates.

## Supported OS Matrix

| Windows Version | Build Range | Desktop Boxes, Tabs, D&D, Rollup, Quick-Hide | Wallpapers (Static & Live), Cursors, Icon Styles, Widgets | Native Desktop Context Menu | Taskbar Alignment & Auto-Hide | Native XAML Taskbar & Start Menu Styling | Start Menu Folder Morph |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Windows 10 (2004–22H2)** | `19041–19045` | Full (`ClassicProgman` / `Win10SplitWorkerW`) | Full (font auto-falls back from `Segoe UI Variable` to `Segoe UI`) | Classic `HKCU` cascading submenu (top-level on Win10) | Auto-Hide (`TaskbarAl` gated off cleanly) | Gracefully disabled with compatibility banner (Win10 Explorer does not host WinUI XAML Taskbar/Start islands) | N/A |
| **Windows 11 21H2** | `22000` | Full (`ClassicProgman` / `Win10SplitWorkerW`) | Full | Full (`IExplorerCommand` in MSIX / Sparse MSIX, or `HKCU` fallback) | Full (`TaskbarAl` + Auto-Hide) | Gracefully disabled (pre-22H2 shell XAML tree) | N/A |
| **Windows 11 22H2 / 23H2** | `22621–22631` | Full | Full | Full | Full | Full (14 Taskbar + 11 Start presets) | Auto-skipped (legacy Start Menu) |
| **Windows 11 24H2 (incl. CFR updates)** | `26100.xxxx` | Full (`Win11RaisedProgman` supported) | Full | Full | Full | Full + **runtime CFR Start Menu profile auto-fallback** | Automatically enabled when live Start tree exposes `StartBlendedFlexFrame` / `StartFolderModal` |
| **Windows 11 25H2 / 26H2 & Future Updates** | `26200+` (verified on `26300.9711`) | Full (`Win11RaisedProgman` + `DWMWA_EXCLUDED_FROM_PEEK`) | Full | Full | Full | Full (14 Taskbar + 13 Start presets) + external hot-updatable `profiles.json` + 30s 2-crash circuit breaker | Full (auto-falls back cleanly if OS animations off or `StartFolderModal` absent) |

## Hardening Measures Implemented

1. **Tamper- & Shim-Proof OS Build Detection (`crates/platform-windows/src/security.rs`, `crates/core/src/windows_compat.rs`)**
   - Reads `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion` (`CurrentBuildNumber` + `UBR`), avoiding compatibility-shimmed `GetVersionEx`.
   - Dynamically falls back to `ntdll.dll!RtlGetVersion` if registry access is restricted.
   - `parse_windows_build_number()` returns `0` (conservative unknown) rather than falsely assuming `22621`, preventing XAML attach attempts on unrecognized builds.

2. **Future Windows Update & CFR Resilience (`crates/platform-windows/src/xaml_styler_worker.rs`, `xaml_styler_pipe.rs`, `crates/core/src/shell_styles.rs`)**
   - **Zero hardcoded binary offsets / zero assembly patching**: uses only Microsoft's documented `InitializeXamlDiagnosticsEx` + `IVisualTreeService3` COM API and external declarative JSON selectors (`assets/shell_styles/profiles.json`, overridable in `%LOCALAPPDATA%\deskr\assets\shell_styles\profiles.json`).
   - **Runtime Start Menu architecture fallback**: Microsoft backports new Start Menu layouts across builds via Controlled Feature Rollout (CFR) cumulative updates (e.g., `26100.xxxx` receiving `StartBlendedFlexFrame`, or `26200+` still on legacy Start Menu). When the primary profile matches `0` XAML elements, Deskr automatically probes alternate Win11 profiles in `profiles.json` and locks onto the matching layout.
   - **Folder Morph auto-gating**: Bound to the matched `blended_flex` visual tree profile rather than a rigid build check, and cleanly no-ops if `StartFolderModal` is absent or OS animations (`SPI_GETCLIENTAREAANIMATION`) are disabled.
   - **Cached `Windows.UI.Xaml.dll` lookup & quiet transient errors**: `InitializeXamlDiagnosticsEx` is resolved once via `OnceLock` (zero refcount leak), gracefully degrades if absent, and suppresses benign `0x80070490` warnings while `StartMenuExperienceHost.exe` is suspended.
   - **Crash circuit breaker & `catch_unwind` COM boundaries**: Every COM entry point in `deskr_xaml_styler.dll` catches unwinds; if `explorer.exe` or `StartMenuExperienceHost.exe` restarts twice within 30 seconds after styling, Deskr auto-reverts to `Initial Setting` and engages `xaml_styler_safe_disabled`.

3. **Win32 API Cross-Build Safety**
   - **Desktop hierarchy (`desktop_hierarchy.rs`)**: Dynamically classifies `Win11RaisedProgman` (24H2/25H2/26H2), `ClassicProgman`, and `Win10SplitWorkerW` at runtime and re-attaches automatically on Explorer restart (`TaskbarCreated`).
   - **EcoQoS (`desktop_session.rs`)**: Treats `ERROR_INVALID_PARAMETER` / `ERROR_NOT_SUPPORTED` from `SetProcessInformation(ProcessPowerThrottling)` as a benign no-op on Windows 10 builds without EcoQoS support.
   - **DirectWrite typography (`crates/render-d2d/src/text.rs`)**: Automatically falls back to `"Segoe UI"` when Windows 11's `"Segoe UI Variable"` font is unavailable on Windows 10.
   - **Taskbar alignment (`personalization_manager.rs`)**: Skips writing Windows 11-only `TaskbarAl` on Windows 10 (`< 22000`) and hides the alignment control in the UI on Windows 10.
   - **Context menu (`shell_context_menu.rs`)**: Skips Sparse MSIX on Windows 10 (`< 22000`) and when running inside a full Microsoft Store MSIX package (which declares `windows.fileExplorerContextMenus` natively).
   - **WebView2 fallback (`webview2_probe.rs`)**: Probes Evergreen WebView2 Runtime registry keys and falls back to the pure-Rust Direct2D Control Center (`deskr.exe --center`) if WebView2 is missing.

## OS-Level Limits

- **Windows 10 & Windows 11 21H2 (`< 22621`)**: Explorer does not host the WinUI XAML Taskbar/Start Menu visual tree used by `InitializeXamlDiagnosticsEx`. Taskbar & Start Menu XAML presets are therefore intentionally unavailable on those builds while all other Deskr features remain fully operational.
- **Future major Windows shell rewrites**: If a future Windows feature update renames XAML element names inside `Taskbar.View.dll` or `StartMenuExperienceHost.exe`, unmatched rules are safely skipped with structured warnings (never crashing Explorer), and updated selector mappings can be shipped via `profiles.json` without binary hacks.
- **WebView2 Evergreen Runtime**: Preinstalled on Windows 11; on minimal Windows 10 installations without WebView2, Deskr automatically falls back to its built-in pure-Rust Direct2D Control Center.
