# Assets Provenance and Licensing

All assets shipped with or referenced by `deskr` must be original or permissively licensed (compatible with `MIT OR Apache-2.0` or CC0/SIL OFL where documented). Zero copied code, zero proprietary third-party assets, and zero third-party product trademarks are permitted.

## Asset Ledger

| Asset Path | Category | Origin / Author | License | Attribution Required | Phase Added | Notes |
|---|---|---|---|---|---|---|
| OS system UI fonts (`Segoe UI Variable` / `Segoe UI`) | Typography | Microsoft Windows OS | OS-provided (not bundled) | No | Phase 0 (baseline) | Referenced by name only; zero font binaries bundled in repo |
| Box UI outline chrome icons (search, chevron, overflow menu, missing indicator) & item fallback placeholder cards | Icons | Original programmatic vector `DrawOp::DrawLine` / `DrawOp::StrokeCircle` / `DrawOp::FillRoundedRect` (`crates/ui-kit/src/box_scene_items.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 1 (M1.4) | Rendered directly via Direct2D stroke/fill primitives on the 4 px grid; zero external icon assets |
| System tray icon (`16x16` four-quadrant rounded frame) | Icons | Original programmatic 32bpp DIB (`crates/platform-windows/src/tray_icon.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 1 (M1.4) | Generated in memory via `CreateDIBSection` + `CreateIconIndirect`; zero `.ico` binaries bundled |
| `locales/en.toml` (118 lines) & `locales/ar.toml` (118 lines) | Localization | Original English & Arabic UI catalogs (`crates/features/src/i18n.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 1 (M1.4) | Enforced exact key parity, zero emojis, zero `!`, zero banned trademarks; bundled in portable `.zip` and per-user installers |
| Phase 1 packaging scripts & manifests (`packaging/wix/deskr.wxs`, `packaging/nsis/deskr.nsi`) | Packaging | Original installer definitions | MIT OR Apache-2.0 (`deskr` original) | No | Phase 1 (M1.5) | Zero external artwork or icon files bundled |
| Built-in `deskr_vector` 17-role SVG cursor pack | Cursors | Original programmatic geometric SVG templates (`crates/core/src/cursor_builtin.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 2 (M2.3) | Pure-Rust vector geometry rasterized per DPI (`100%/125%/150%/200%`) via `--worker`; zero third-party cursor binaries |
| Built-in `.deskrtheme` presets (`fluent_calm`, `slate_dark`, `paper_light`) & programmatic SVG preview cards | Themes | Original programmatic manifests and preview SVGs (`crates/core/src/themes.rs`) | MIT OR Apache-2.0 (`deskr` original) | No | Phase 2 (M2.4) | Pure-Rust PKZIP Stored `.deskrtheme` bundles; zero third-party theme assets |
| Built-in sample wallpapers (planned) | Wallpapers | Original / CC0 | CC0-1.0 | No | Phase 2 (planned) | Minimal bundled set only |
